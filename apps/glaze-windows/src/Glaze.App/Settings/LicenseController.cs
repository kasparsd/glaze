using Glaze.Core;
using Microsoft.UI.Dispatching;

namespace Glaze.App.Settings;

/// <summary>
/// The license as the License page sees it (LicenseController.swift): the state to show and what people can do about it.
/// Fixture-driven: nothing is stored and nothing is sent. Adding a license accepts anything <see cref="LicenseEntry.Stub"/>
/// accepts and becomes the family supporter fixture; Check license finds nothing newer.
/// </summary>
public sealed class LicenseController
{
    readonly DispatcherQueueTimer _timer;

    public LicenseController(LicenseView view)
    {
        View = view;
        _timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
    }

    public LicenseView View { get; private set; }

    public LicensePaneModel Model => LicensePaneModel.From(View);

    public event Action? Changed;

    void Set(LicenseView v) { View = v; Changed?.Invoke(); }

    /// <summary>Adds the pasted text. Returns why it wasn't added, or null when it was.</summary>
    public LicenseEntryError? Add(string text)
    {
        if (LicenseEntry.Stub(text) is { } error) return error;
        var token = new string(text.Where(c => !char.IsWhiteSpace(c)).ToArray());
        Set(View with
        {
            State = LicenseState.Supporter(UpdateLicenseFixtures.FamilyPayload),
            Token = token, Result = null, LastError = null, Draft = null,
        });
        return null;
    }

    public void Remove() => Set(View with { State = LicenseState.Unregistered, Token = null, Result = null, LastError = null, Draft = null });

    /// <summary>Check license: asks the server regardless of the schedule. Fixture: nothing newer.</summary>
    public void Check()
    {
        if (View.Token is null || View.IsChecking) return;
        Set(View with { IsChecking = true, Result = null, LastError = null });
        _timer.Interval = TimeSpan.FromSeconds(1.5);
        _timer.IsRepeating = false;
        void Tick(DispatcherQueueTimer t, object a)
        {
            t.Tick -= Tick;
            var through = View.State.Payload?.Pt;
            Set(View with { IsChecking = false, Result = through is null ? null : LicenseText.UpToDate(through) });
        }
        _timer.Tick += Tick;
        _timer.Start();
    }

    public void DismissResult() => View = View with { Result = null, LastError = null };

    /// <summary>The dialog a fixture opened has been shown once.</summary>
    public LicenseDraft? TakeDraft()
    {
        var d = View.Draft;
        View = View with { Draft = null };
        return d;
    }
}
