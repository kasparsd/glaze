using Glaze.Core;
using Microsoft.UI.Xaml.Controls;

namespace Glaze.App.Settings;

/// <summary>
/// Enter license: a ContentDialog with one TextBox (HIG equivalent: a sheet with a field on the Mac). Add license stays disabled
/// until something is pasted; if the text can't be read the dialog stays open and says why, so a wrong paste is never stored.
/// </summary>
public sealed partial class EnterLicenseDialog : ContentDialog
{
    public EnterLicenseDialog(LicenseDraft draft, bool replacing)
    {
        InitializeComponent();
        Title = replacing || draft.Replacing ? "Use a different license" : "Enter a license";
        Intro.Text = replacing || draft.Replacing
            ? "Paste the new license from your email. " + LicenseText.ReplaceDescription
            : LicenseText.EnterDescription;
        if (draft.Note is { } note)
        {
            NoteBar.Severity = draft.NoteIsProblem ? InfoBarSeverity.Warning : InfoBarSeverity.Informational;
            NoteBar.Message = note;
            NoteBar.IsOpen = true;
        }
        Field.Text = draft.Text;
        if (draft.Error is { } error) { ErrorBar.Message = error; ErrorBar.IsOpen = true; }
        IsPrimaryButtonEnabled = draft.Text.Trim().Length > 0;
    }

    /// <summary>What was pasted.</summary>
    public string Text => Field.Text;

    void OnTextChanged(object sender, TextChangedEventArgs e)
    {
        IsPrimaryButtonEnabled = Field.Text.Trim().Length > 0;
        ErrorBar.IsOpen = false;
    }

    void OnAdd(ContentDialog sender, ContentDialogButtonClickEventArgs args)
    {
        if (LicenseEntry.Stub(Field.Text) is not { } error) return;
        args.Cancel = true; // stay open and say why
        ErrorBar.Message = error.Message;
        ErrorBar.IsOpen = true;
    }
}
