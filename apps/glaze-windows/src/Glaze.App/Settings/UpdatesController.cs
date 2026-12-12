using Glaze.Core;
using Microsoft.UI.Dispatching;

namespace Glaze.App.Settings;

/// <summary>
/// The updater as the Updates page sees it: holds the <see cref="UpdateState"/> and answers the person's choices. This is the
/// fixture-driven stand-in for WinSparkle (docs/approach/app-updates.md, "Windows"): nothing here touches the network. A check
/// finds nothing, an install walks through download, prepare and "ready to install". Port of FixtureUpdaterBackend.
/// </summary>
public sealed class UpdatesController
{
    readonly DispatcherQueueTimer _timer;
    DateTimeOffset _now = UpdateLicenseFixtures.Now;

    public UpdatesController(UpdateState state)
    {
        State = state;
        _timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
    }

    public UpdateState State { get; private set; }

    public UpdatesPaneModel Model => UpdatesPaneModel.From(State, _now);

    /// <summary>Raised on the UI thread whenever anything the page shows changed.</summary>
    public event Action? Changed;

    void Set(UpdateState s) { State = s; Changed?.Invoke(); }

    public void Check()
    {
        if (State.Phase.IsBusy) return;
        Set(State with { Phase = UpdatePhase.Checking });
        Later(1.5, () =>
        {
            _now = _now.AddSeconds(2);
            Set(State with { Phase = UpdatePhase.UpToDate(_now), LastCheck = _now });
        });
    }

    public void Respond(UpdateAction action)
    {
        var offer = State.Phase.Offer;
        switch (action)
        {
            case UpdateAction.TryAgain: Check(); break;
            case UpdateAction.DownloadAndInstall when offer is not null: Download(offer, 0); break;
            case UpdateAction.RestartToUpdate when offer is not null: Set(State with { Phase = UpdatePhase.Installing(offer) }); break;
            case UpdateAction.Later or UpdateAction.Skip or UpdateAction.Cancel:
                _timer.Stop();
                Set(State with { Phase = UpdatePhase.Idle });
                break;
        }
    }

    void Download(UpdateOffer offer, double progress)
    {
        if (progress >= 1)
        {
            Set(State with { Phase = UpdatePhase.Preparing(offer, null) });
            Later(1.2, () => Set(State with { Phase = UpdatePhase.ReadyToInstall(offer) }));
            return;
        }
        Set(State with { Phase = UpdatePhase.Downloading(offer, progress) });
        Later(0.25, () => Download(offer, progress + 0.1));
    }

    public void SetAutoCheck(bool on) => Set(State with { AutoCheck = on });
    public void SetAutoDownload(bool on) => Set(State with { AutoDownload = on });

    /// <summary>The person has read what changed in this version (no redraw: the page is on its way out or has shown it).</summary>
    public void AcknowledgeWhatsNew() => State = State with { UpdatedFrom = null };

    /// <summary>The bar's close button: "Later" on an offer, dismiss on "what changed".</summary>
    public void CloseNews()
    {
        if (State.Phase.Offer is not null) Respond(UpdateAction.Later);
        else { AcknowledgeWhatsNew(); Changed?.Invoke(); }
    }

    void Later(double seconds, Action then)
    {
        _timer.Stop();
        _timer.Interval = TimeSpan.FromSeconds(seconds);
        _timer.IsRepeating = false;
        void Tick(DispatcherQueueTimer t, object a) { t.Tick -= Tick; then(); }
        _timer.Tick += Tick;
        _timer.Start();
    }
}
