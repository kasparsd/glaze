using Glaze.Core;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace Glaze.App.Settings;

/// <summary>
/// One release's notes as formatted text, like an App Store "What's New": paragraphs, bulleted items and subheadings in the
/// order written. Plain TextBlocks with text styles (no WebView, no rich-text editor). Inline Markdown: bold, italics, code, links.
/// </summary>
public static class ReleaseNotesView
{
    public static StackPanel Build(IReadOnlyList<ChangelogBlock> blocks, string? emptyText = null)
    {
        var panel = new StackPanel { Spacing = 6 };
        if (blocks.Count == 0 && emptyText is not null)
        {
            panel.Children.Add(new TextBlock { Text = emptyText, Opacity = 0.7 });
            return panel;
        }
        foreach (var block in blocks)
        {
            switch (block.Kind)
            {
                case ChangelogBlockKind.Paragraph:
                    panel.Children.Add(Text(block.Text));
                    break;
                case ChangelogBlockKind.Bullet:
                {
                    var row = new Grid { ColumnSpacing = 8, Margin = new Thickness(4, 0, 0, 0) };
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                    row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                    var dot = new TextBlock { Text = "•", Opacity = 0.7 };
                    AutomationHidden(dot);
                    var text = Text(block.Text);
                    Grid.SetColumn(text, 1);
                    row.Children.Add(dot);
                    row.Children.Add(text);
                    panel.Children.Add(row);
                    break;
                }
                default:
                {
                    var heading = Text(block.Text);
                    heading.Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"];
                    heading.Margin = new Thickness(0, 6, 0, 0);
                    panel.Children.Add(heading);
                    break;
                }
            }
        }
        return panel;
    }

    static void AutomationHidden(UIElement e) =>
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAccessibilityView(e, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);

    static TextBlock Text(string markdown)
    {
        var tb = new TextBlock { TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
        foreach (var span in InlineMarkdown.Parse(markdown))
        {
            switch (span.Style)
            {
                case InlineStyle.Link when Uri.TryCreate(span.Url, UriKind.Absolute, out var uri):
                {
                    var link = new Hyperlink { NavigateUri = uri };
                    link.Inlines.Add(new Run { Text = span.Text });
                    tb.Inlines.Add(link);
                    break;
                }
                default:
                {
                    var run = new Run { Text = span.Text };
                    if (span.Style == InlineStyle.Bold) run.FontWeight = FontWeights.SemiBold;
                    if (span.Style == InlineStyle.Italic) run.FontStyle = Windows.UI.Text.FontStyle.Italic;
                    if (span.Style == InlineStyle.Code) run.FontFamily = new FontFamily("Consolas");
                    tb.Inlines.Add(run);
                    break;
                }
            }
        }
        return tb;
    }
}
