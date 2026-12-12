# Glaze for Windows: build plan

Status: plan (2026-12-12). Nothing here is built. The design of the surfaces is
[docs/apps/windows.md](../apps/windows.md); this page is how to build them: framework, process
model, packaging, testing and release, and the order to do it in.

**Goal.** A Windows PC runs Glaze instead of the official Backblaze client: same backups, much
less CPU, a tray icon and window that say "Uploaded to Backblaze" or what needs attention. The
macOS app is the source of truth for states, wording and flows
([macos-app.md](macos-app.md)); Windows follows it with Fluent components.

## Decisions in one table

| Question | Choice | Main reason |
|---|---|---|
| UI framework | **WinUI 3** (Windows App SDK 2.x, stable channel) in **C# on .NET 10 LTS** | The platform vendor's own native UI stack; the only one that gives Windows 11 Settings-style controls without drawing them |
| Engine | The existing Rust `bzclient.exe`, bundled; the app holds no backup logic | [one-engine.md](one-engine.md); same contract as macOS |
| App ↔ engine | The macOS JSON contract, unchanged (`status --all --json`, `signin --json`, `ls --json`, …) | One contract, two apps, shared test fixtures |
| Where the daemon runs | **A Windows service** (LocalSystem) running `bzclient daemon`, in its smaller form: status file, service control codes, UAC for admin commands. No per-user mode. The app runs unelevated in the user session | Decided 2026-12-12, see [below](#the-daemon-a-windows-service-decided-2026-12-12) |
| Packaging | **Signed MSI** built with WiX Toolset (open source), per-machine; portable `bzclient.exe` zip for CLI users | The service needs a per-machine install; MSI `ServiceInstall` / `ServiceControl` register it and stop and start it on upgrade |
| Updates | WinSparkle reading the same appcast as Sparkle on macOS; winget manifest each release | Already recommended in [app-updates.md](app-updates.md#windows); one release feed |
| Architectures | **x64 and ARM64**, both native | Windows on ARM laptops are common now; a Mac developer's Windows VM is ARM64 |
| Minimum OS | Windows 10 22H2 (19045) and Windows 11 | Many Backblaze households still run 10; the Windows App SDK supports it and Mica falls back on its own |
| Unit tests | MSTest on Microsoft.Testing.Platform | Microsoft's runner, and it has a UI-thread test mode for WinUI 3 |
| UI tests | FlaUI (UI Automation) against a fake `bzclient`; Axe.Windows for accessibility | WinAppDriver is unmaintained; UIA is what Narrator reads, so the tests double as accessibility checks |
| Code signing | SignPath Foundation (free for OSS), Azure Artifact Signing as fallback | No paid certificate on a contributor's machine; signing only happens in CI on release |

## UI framework

The rule in `AGENTS.md`: build from the platform's standard components, follow its guidelines
([Fluent / Windows app design](https://learn.microsoft.com/en-us/windows/apps/design/)), never
draw look-alikes. That decides most of it.

**Chosen: WinUI 3 + C#.** NavigationView, InfoBar, ComboBox, ToggleSwitch, ContentDialog,
TeachingTip, ProgressRing and the Windows Community Toolkit's `SettingsCard` / `SettingsExpander`
(the controls Windows Settings, PowerToys and Dev Home are built from) cover every surface in the
design doc. Mica, rounded corners, light/dark, high contrast and accent colour come from the
system. C# is the language most Windows contributors already write.

| Rejected | Why |
|---|---|
| Tauri, Electron, Flutter, Slint, egui | Draw their own controls or render HTML; that is the look-alike the rules forbid. Tauri would keep everything in Rust, but every control would be a web imitation |
| Rust + WinUI via `windows-rs` | No supported XAML/WinUI projection for Rust; we would be the first to maintain one |
| C++/WinRT | Supported but in maintenance mode, slower to build, and far fewer contributors |
| WPF with the Fluent theme | Real and supported, a reasonable fallback, but its Fluent theme approximates Windows 11 controls; WinUI is what the Settings app uses |
| MAUI, Uno, Avalonia | Cross-platform layers. No tray support (MAUI), or their own renderer (Uno on Skia, Avalonia). Each platform gets its own native app here instead |

**Libraries** (all MIT, from Microsoft or the .NET Foundation, so few third-party risks):

- `Microsoft.WindowsAppSDK` 2.x, **self-contained** (`WindowsAppSDKSelfContained`), so the MSI doesn't
  have to install the Windows App SDK runtime.
- `CommunityToolkit.Mvvm` (source-generated view models, trim- and AOT-safe) and
  `CommunityToolkit.WinUI.Controls.SettingsControls`.
- `Microsoft.Windows.CsWin32` for the few Win32 calls WinUI doesn't wrap: `Shell_NotifyIcon` for
  the tray icon, window placement for the flyout, `ShellExecute` with `runas` for the elevated
  takeover step.
- Toasts through the Windows App SDK `AppNotificationManager`. Registration needs a Start menu
  shortcut with an AppUserModelID, which the MSI creates.

**Native AOT.** Publish trimmed and Native AOT (supported for WinUI 3 since Windows App SDK 1.6).
The app sits in the tray all day and the product's claim is low resource use, so idle memory and
start time are measured from the first build. The budget: under 40 MB working set while idle with
the window closed. Check that budget on real hardware before treating it as a requirement.

**The tray icon has no WinUI control.** The icon itself is the Win32 notification area API.
The flyout is a WinUI window with no title bar placed above the icon, holding standard controls.
Windows' own flyouts work the same way, so this is not a drawn imitation of a system control. The
code comment cites the
[notification area guidance](https://learn.microsoft.com/en-us/windows/win32/uxguide/winenv-notification),
as `AGENTS.md` rule 6 requires. The right-click menu is a WinUI `MenuFlyout`. We write about
200 lines against `Shell_NotifyIcon` ourselves rather than depend on H.NotifyIcon. Revisit that
if the Windows App SDK adds a tray API.

## The daemon: a Windows service (decided 2026-12-12)

**Decision.** `bzclient daemon` runs as a Windows service under LocalSystem from the first
release. There is no per-user mode. The tray app always runs unelevated in the user's session.

### Why

1. **The install needs admin anyway.** The lead use is taking over from the official client:
   stopping and disabling `bzserv` and reading `C:\ProgramData\Backblaze\bzdata`. A per-user
   daemon would not spare the first user a UAC prompt.
2. **A per-user daemon backs up less than the client it replaces.** The official `bzserv` runs as
   a service. A per-user process can't read other users' folders or locked files (Outlook `.pst`,
   databases), and it uploads nothing while nobody is signed in. The engine already keeps
   unreadable files from being published as deleted (`scan.rs`, "unreadable is not deleted"), so
   nothing would be lost on the server. But a family PC would read "Needs attention" from the
   first day after a switch.
3. **Switching later costs more than starting here.** The data dir, installer scope and every
   existing install would all have to move from per-user to per-machine.
4. **One model, not two.** Duplicati offers both a tray-hosted engine and a service. Its forum
   shows the cost: two engines on two ports, and users unsure which one the tray shows.

What other backup apps do, for reference: Backblaze, CrashPlan, Carbonite, IDrive and Veeam Agent
run a service with a per-user tray app. Duplicati offers both modes. KopiaUI and the sync apps
(OneDrive, Dropbox) run per-user. Every whole-machine product is in the first group.

### The smaller service

The service doesn't carry every CLI command over a named pipe. Each need gets the simplest
Windows mechanism that is safe for it, so the JSON contract and CLI commands the macOS app uses
stay as they are:

| Need | Mechanism | Size |
|---|---|---|
| Status | The service writes `status.json` (the `status --all --json` document) atomically into a folder users can read. Unelevated `bzclient status --all --json` reads it and prints it unchanged. Backblaze's tray works much the same way, from files in `bzdata` | S |
| Pause, resume, Back up now | Service control codes in the user-defined range (128–255). The service's security descriptor lets interactive users send `SERVICE_USER_DEFINED_CONTROL` and nothing else. `bzclient pause` / `resume` / `backup --all` send them when the service is installed | S |
| Setup, sign-in, folders, recovery key, remove, takeover, Open at login | The app starts `bzclient` elevated (`ShellExecute` with `runas`; one UAC prompt). The elevated process writes the data dir directly, as the CLI does on macOS, and signals the service to reload. `signin --json` keeps its JSON-lines dialogue over the elevated child's stdin and stdout | S |
| Browse and restore | First release: elevated `bzclient ls --json` / `restore`, writing only to the path the user picked. Later: a named pipe used only for `ls` and streaming file contents to an unelevated `bzclient`, which writes the file as the user | S, then M |
| Locked files | VSS snapshots, taken only when a file is locked. Its own phase | M–L |
| Service host and install | The `windows-service` crate (MIT/Apache) for the service main, stop and pre-shutdown and power events. The WiX MSI declares the service (delayed auto-start, restart on failure); `bzclient service install` does the same for CLI-only users | M |

The total is M, against L for the full pipe design.

### Rules that hold regardless

- **The tray app never runs elevated.** Elevated processes can't send toasts, and an elevated UI is
  attack surface. Only short-lived `bzclient` children are elevated, and only for the commands above.
- **Restore never writes as SYSTEM anywhere but the path the user chose.** While restore runs
  elevated it refuses a destination that exists or that resolves through a link elsewhere. The pipe
  phase removes elevation from restore altogether.
- **Unreadable is never deleted.** A cross-platform e2e test pins this (roadmap E21).
- **Secrets stay SYSTEM-only.** The data dir is `C:\ProgramData\Glaze`: SYSTEM and Administrators
  have full control and nobody else can read it. Keys are sealed with DPAPI (machine scope). Only
  the `status` folder is readable by Users, and it holds nothing secret: paths, counts and health.
- **Running as SYSTEM changes some defaults.** `%USERPROFILE%` and mapped network drives are not
  the user's. OneDrive placeholders read by another account fail with a cloud-provider error
  instead of downloading; handle that as "not downloaded", never as unreadable or deleted. Toasts
  come from the tray app, which watches `status.json`.

## Project layout

```
apps/glaze-windows/
  Glaze.Windows.slnx
  Directory.Packages.props        central package versions, lock files on
  src/Glaze.Core/                 net10.0, no Windows references: contract models, overall state,
                                  wording, runner interface, signin/setup state machines
  src/Glaze.App/                  net10.0-windows, WinUI 3: tray, flyout, window, setup, toasts
  src/Glaze.Installer/            WiX v6 project: MSI, service, shortcut + AUMID, upgrade rules
  tests/Glaze.Core.Tests/         MSTest; runs on any OS
  tests/Glaze.App.Tests/          MSTest UI-thread tests for view models and controls
  tests/Glaze.App.UITests/        FlaUI + Axe.Windows against the packaged app and fake-bzclient
  tools/FakeBzclient/             replays fixture JSON and scripted signin dialogues
  snapshots/                      UIA text dumps per state (like the macOS menu-*.txt) + PNGs
```

`Glaze.Core` mirrors `apps/glaze-macos/Sources/GlazeCore` file for file (`Models`,
`OverallState`, `Strings`, `StatusStore`, `Runner`, `Signin`, `SetupCoordinator`,
`RestoreBrowser`, `Takeover`). Because it has no Windows dependency, contributors on macOS or Linux
can build and test it, and the core tests run in the Ubuntu CI job.

**Keeping two apps from drifting.** Swift and C# both turn `status --json` into a state, a
headline and rows. That logic is small but it is the product's voice, so:

1. Add language-neutral fixtures, `conformance/app-status/*.json`. Each holds a status document and
   the expected overall state, headline, per-backup lines and primary action. The macOS tests and
   `Glaze.Core.Tests` both read them. A wording change lands in the fixtures first, like protocol
   vectors do.
2. Later, consider moving the state derivation into `bzengine::app` and emitting it in
   `status --json` (`overall` field). That would match the one-engine decision. Wording stays in
   each app because it is localized.

## Engine work Windows needs first

These are Rust changes. They belong in `bzengine`, not in the app.

| Item | Why |
|---|---|
| Windows CI green again (roadmap P2: "Windows Rust tests paused") | Nothing below can be trusted until `cargo test` passes on `windows-latest` |
| Unreadable-is-not-deleted e2e scenario, all platforms (roadmap E21) | The rule exists in `scan.rs`; a takeover that meets files it can't read must never publish `-` lines for them. Pin it before the service work moves code around |
| Service host: `bzclient daemon --service` on the `windows-service` crate; `service.rs` Windows kind registers it with the security descriptor above (roadmap W2) | `bzclient service install` only knows launchd and systemd today |
| `status.json` written by the daemon on every state change; unelevated `status --all --json` reads it when the service is installed (W2) | The tray app's only source of state; no pipe needed |
| Service control codes for pause, resume and Back up now; the CLI sends them (W2) | Also closes roadmap E6 on Windows: Back up now becomes a daemon trigger, not a child process |
| Data dir `C:\ProgramData\Glaze` with its ACL, a Users-readable `status` folder, DPAPI machine-scope sealing for keys (W1) | Secrets readable only by SYSTEM and Administrators |
| **OneDrive and other cloud placeholders**: never hydrate a file with `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` by accident; back them up only through the planned OneDrive source budget | A scan that reads placeholders downloads the user's whole OneDrive. That is a resource bug and a support disaster |
| Reparse points and junctions (`C:\Users\x\Application Data` loops), case-insensitive renames, long paths, alternate data streams (skip, as the official client does: verify) | Windows-only filesystem behaviour |
| VSS snapshot reads, only for files that fail to open with a sharing violation (W6) | Locked files. When the official client uses VSS is UNKNOWN: capture it first |
| Low-priority IO and CPU (`PROCESS_MODE_BACKGROUND_BEGIN`, EcoQoS) and respecting Energy saver | The "far less CPU" promise, Windows-style |
| Windows `bz_done` / path format captures where not yet verified | Takeover on Windows passed on production (roadmap B4, machine 2). Any further path or volume detail must come from a capture of the official Windows client, not a guess |

## Testing

Four layers. Each runs in CI on every PR; nothing touches Backblaze production.

1. **Engine on Windows.** `cargo test` on `windows-latest` (x64) and `windows-11-arm` (ARM64;
   GitHub's hosted ARM runners are free for public repositories). Run the existing `npm run e2e` suite on
   Windows too: `bzclient.exe` against the emulator, byte-exact restore. Add Windows scenarios to
   `e2e/scenarios/`: a file locked by another process, a 300-character path, a junction loop, a
   OneDrive-style placeholder (made with the Cloud Files API in the test), case-only rename, drive
   letter change of a removable volume.
2. **Core logic.** `Glaze.Core.Tests` (MSTest, Microsoft.Testing.Platform) over the shared
   `conformance/app-status` fixtures, plus the signin JSON-lines state machine against scripted
   dialogues. Runs on Linux and Windows.
3. **UI-thread tests.** `Glaze.App.Tests` with MSTest's WinUI UI-thread mode for view models,
   converters and controls that must be created on the UI thread.
4. **UI automation.** `Glaze.App.UITests` installs the MSI on the runner, points the app at
   `FakeBzclient` (`GLAZE_BZCLIENT`, the same override macOS uses), and for each fixture state:
   - opens the flyout and window with FlaUI (UIA3) and dumps the UI Automation tree as text into
     `snapshots/windows/*.txt`. That is the reviewable snapshot, like the macOS `menu-*.txt`, and
     the test fails on an unexpected diff.
   - runs Axe.Windows (Microsoft's open-source engine behind Accessibility Insights) on every
     window: names, roles, keyboard focus and contrast.
   - captures PNGs in light, dark and a high-contrast theme as **CI artifacts, not a pixel gate**.
     Font rendering and DPI make pixel diffs flaky. `AGENTS.md` rule 8 still applies: a person looks at them.
   - drives setup end to end (fake challenge → code → recovery key → folders) using keyboard
     only, so `Enter`/`Esc` default and cancel buttons are proven.

**Service tests.** GitHub's Windows runners run as an administrator, so the e2e job installs the
service for real. It creates a standard local user (`net user`) and, as that user, checks that
`bzclient status --all --json` works, that pause and resume work, and that reading the data dir,
stopping the service and every admin command are refused. It also asserts that a restore run
elevated refuses an existing destination and one reached through a junction.

**Install and upgrade tests** (release candidates): install the previous release, upgrade to the
candidate, check that the service handed over without losing a pass. Then uninstall and check that
nothing remains apart from the data dir, which is kept on purpose.

**Manual checks before a release**, written as a short checklist in the app README: Narrator
pass, 200% scaling, Windows 10 VM, a real takeover from the official client on a test PC (never
the developer's own backup first), tray icon in the overflow on a clean profile.

## Open source specifics

- **Builds with free tools only.** `dotnet build` / `dotnet test` from the command line;
  Visual Studio Community, Rider or VS Code with C# Dev Kit all work. No paid SDKs, no private
  feeds. `make win` mirrors `make mac-run`.
- **A licence file.** The repo has no `LICENSE` file (only `license = "MIT"` in `Cargo.toml`).
  SignPath Foundation and winget both want one. Add it before applying.
- **Signing without secrets in forks.** PR builds are unsigned. Release tags run a workflow that
  sends artifacts to SignPath (manual approval in SignPath's UI) and never exposes a key to
  `pull_request` jobs. Fallback: Azure Artifact Signing (~$10/month; check eligibility for the
  publisher's country).
- **Supply chain**, matching `deny.toml` for Rust: NuGet Central Package Management with
  `packages.lock.json` and locked restore in CI, Dependabot for NuGet and GitHub Actions,
  `dotnet list package --vulnerable` as a failing step, a CycloneDX SBOM attached to each release,
  and GitHub artifact attestations (build provenance) on the MSI and `bzclient.exe`.
- **Reproducible inputs.** Pin the .NET SDK in `global.json` next to `rust-toolchain.toml`. Pin
  Actions by commit SHA.
- **Trademarks.** The app is "Glaze". Backblaze is named only as a destination, never in the
  app name, icon or installer publisher.
- **Mocks stay in step.** `apps/mocks/src/lib/shells/windows` changes with each surface, with
  Implemented / Future / Not built yet labels kept accurate.

## Order of work

| Phase | Delivers | Done when |
|---|---|---|
| 0. Groundwork (W1, E21, P2) | Windows CI green on x64 and ARM64; data dir, ACLs and DPAPI; placeholder safety; the unreadable-is-not-deleted scenario; `LICENSE`; `conformance/app-status` fixtures used by the macOS tests | `npm run e2e` passes on Windows |
| 1. Service (W2) | Service host, `status.json`, control codes, `service install`; the service tests above | The service runs on a clean Windows 11 VM; a standard user can see status and pause, and nothing more |
| 2. Glance (W3) | `Glaze.Core`; tray icon, flyout, right-click menu, tooltip; Pause, Back up now, Open logs, Exit Glaze; Needs-attention toast | All eight states render from fixtures; UIA snapshots and Axe pass |
| 3. Takeover, setup and release (W4, W5) | Detect the official client; elevated takeover (`bzclient inherit`) with the macOS safety steps; new-backup setup (`signin --json`, recovery key, folders); "Keep Glaze in view" and Startup steps; WiX MSI (x64, ARM64), WinSparkle, SignPath signing, winget manifest; elevated restore of one file | A test PC switches from the official client and keeps uploading with 0 refused; a signed release installs and upgrades itself on Windows 10 and 11 |
| 4. Locked files (W6) | VSS for files that fail with a sharing violation | An open Outlook `.pst` uploads; no snapshot is left behind after a crash |
| 5. Window and restore pipe (W7) | NavigationView: Overview, Restore over the restore-only pipe (no elevation), Activity, and the five Settings panes as the macOS app builds them | Parity with the macOS app's built surfaces |
| Later | OneDrive source budget, Controlled folder access guidance, Energy saver, Explorer "Restore previous version…" (`IExplorerCommand`; needs sparse package identity) | Each one ships behind its own roadmap item |

Phase 2 can start alongside phases 0 and 1: `Glaze.Core` and the flyout need only fixtures, not a working service.

## Still unknown: verify, don't guess

- Whether the official Windows client backs up alternate data streams, and how it records
  junctions. Capture this before Glaze decides; see [protocol-parity.md](protocol-parity.md).
- When the official Windows client takes VSS snapshots (every pass, or only for locked files), and
  whether it backs up other users' folders by default. Capture both on a two-account test PC
  before W6.
- Whether the Windows App SDK adds a notification-area API. Check each 2.x release note before
  writing the Win32 wrapper.
- Whether Native AOT with WinUI 3 and the Community Toolkit settings controls stays warning-free
  at the versions we pin. A trimming warning is a build failure, as availability warnings are on
  macOS.
- Whether WinUI 3 UI tests run reliably on GitHub's Windows Server runners. If they don't, run the
  UI job on a self-hosted Windows 11 runner and keep the rest hosted.
