using Glaze.Core;
using Microsoft.UI.Dispatching;

namespace Glaze.App.Setup;

/// <summary>
/// Stands in for the engine until the setup window is wired to bzclient: every request takes a moment and
/// then succeeds, so each step can be walked in the real window. To see the failures: sign in with the
/// password <c>wrong</c>; an email containing <c>sms</c> asks for a texted code; a Glaze server asks for an
/// authenticator code; the code that works is <c>123456</c>.
/// </summary>
internal sealed class SetupSimulator
{
    const string Key = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567";
    static readonly TimeSpan Delay = TimeSpan.FromMilliseconds(1400);

    readonly SetupSession _session;
    readonly DispatcherQueue _ui;
    readonly Action _close;

    public SetupSimulator(SetupSession session, DispatcherQueue ui, Action close)
    {
        _session = session; _ui = ui; _close = close;
    }

    public void Run(SetupRequest request)
    {
        if (request == SetupRequest.None) return;
        if (request == SetupRequest.Close) { _close(); return; }
        _ = Complete(request);
    }

    async Task Complete(SetupRequest request)
    {
        await Task.Delay(Delay);
        _ui.TryEnqueue(() =>
        {
            var s = _session.State;
            switch (request)
            {
                case SetupRequest.CheckTakeover:
                    _session.CompleteTakeoverCheck(new TakeoverFindings(120_345, 120_102, 412_000_000_000, 243, 1_300_000_000), null);
                    break;
                case SetupRequest.TakeOver:
                    _session.CompleteTakeover(null);
                    break;
                case SetupRequest.SignIn:
                    if (s.Password == "wrong") _session.CompleteSignInFailed(SetupText.BadPassword);
                    else if (s.Email.Contains("sms", StringComparison.OrdinalIgnoreCase)) _session.CompleteSignInNeedsCode("sms");
                    else if (s.Choice == DestinationChoice.GlazeServer && s.Step == SetupStepKind.SignIn) _session.CompleteSignInNeedsCode("totp");
                    else Register(s);
                    break;
                case SetupRequest.SubmitCode:
                    if (s.Answer == "123456") Register(s);
                    else _session.CompleteSignInFailed(s.CodeType == "sms" ? SetupText.BadTextedCode : SetupText.BadCode);
                    break;
                case SetupRequest.StartBackup:
                    if (_session.CompleteBackupStarted() == SetupRequest.Close) _close();
                    break;
                case SetupRequest.CreateNewKey:
                    _session.CompleteNewKey(Key);
                    break;
            }
        });
    }

    void Register(SetupState _) => _session.CompleteRegistered(Key);
}
