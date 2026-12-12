# Windows development VM (UTM, Apple silicon)

A Windows 11 arm64 VM on the Mac for building and testing the Windows app
([docs/approach/windows-app.md](../../docs/approach/windows-app.md)): WinUI 3 doesn't build or run on
macOS, and Docker on a Mac can't run Windows. `bzclient.exe` alone also runs under Wine
([bench/windows](../../bench/windows/README.md)); this VM is for everything Wine can't do.

Windows installs itself, signs in to a local account, installs the UTM guest tools (network,
display, guest agent) and the OpenSSH server with a key made on this Mac. After that the Mac drives
it over SSH.

## Create it

Needs UTM 4.2 or later, a Windows 11 **arm64** ISO (any language; Microsoft's download page or
CrystalFetch) and about 35 GB free.

```sh
mkdir -p tools/windows-vm/.build
curl -fL -o tools/windows-vm/.build/utm-guest-tools.iso https://getutm.app/downloads/utm-guest-tools-latest.iso
tools/windows-vm/make-unattend-iso.sh ~/Downloads/<Win11-arm64>.iso
tools/windows-vm/create-vm.sh ~/Downloads/<Win11-arm64>.iso
```

The install takes about 30 minutes. `C:\glaze-setup.log` in the VM shows the first sign-in steps;
`C:\glaze-setup.done` appears when they have finished.

- The VM is called "Glaze Windows": 4 cores, 6 GB memory, an 80 GB disk that grows on demand,
  shared network. `GLAZE_VM_NAME`, `GLAZE_VM_CORES`, `GLAZE_VM_MEMORY_MB` and `GLAZE_VM_DISK_MB`
  change them.
- The account is `glaze`, signed in automatically, because WinUI tests need a desktop session. Its
  password is in `tools/windows-vm/.build/password` (git-ignored, this Mac only). SSH accepts only
  the key `~/.ssh/glaze-win-vm`.
- The edition is Pro, not activated. Windows runs unactivated with a watermark; enter a licence in
  Settings if you have one.
- Windows Update's automatic installs are left on; restart the VM when it asks.

## Use it

```sh
make win-ip                      # the VM's address
make win-ssh                     # PowerShell in the VM
make win-sync                    # copy this checkout to C:\glaze (tracked + untracked, not ignored)
tools/windows-vm/win.sh run 'cargo test -p bzengine'
tools/windows-vm/win.sh fetch 'C:/glaze/apps/glaze-windows/snapshots' ./snapshots-from-vm
```

`sync` copies; it doesn't delete files removed on the Mac. Remove `C:\glaze` for a clean copy.

## Developer tools

```sh
make win-provision
```

Installs Git, Visual Studio Build Tools 2026 (MSVC for ARM64, the Windows SDK and Clang, which the
`ring` crate needs on ARM64), rustup and the .NET 10 SDK from winget, all arm64 native
([provision.ps1](provision.ps1)). It skips what is already there and adds components missing from
an existing Build Tools install, so it's safe to run again. Restart the VM after the first run;
the Build Tools installer asks for it. The Rust toolchain itself comes from `rust-toolchain.toml` on the
first `cargo` run in `C:\glaze`. About 10 GB.

UI tests will need to run in the signed-in desktop session, not the SSH session; the runner for that
comes with `Glaze.App.UITests`.

## GUI apps and screenshots

SSH sessions have no desktop, so a GUI app started from one never appears. `desktop` runs a
PowerShell command in the session of the user signed in at the console (a one-shot scheduled task
with an interactive logon), and `screenshot` captures that screen to a PNG on the Mac:

```sh
tools/windows-vm/win.sh desktop "Start-Process notepad"
tools/windows-vm/win.sh screenshot shot.png
tools/windows-vm/win.sh appshot 'C:\glaze\…\Glaze.App.exe' '--open settings' shot.png 6
```

`appshot` starts an app, waits, captures the screen and stops the app while holding a lock, so
parallel agents sharing the one desktop don't capture each other's windows.

`GLAZE_VM_DIR='C:\glaze-other'` gives `sync` and `run` a separate copy of the checkout, so two
agents can build at once without sharing `obj` folders.

## Files

| File | What |
|---|---|
| `autounattend.xml.in` | Unattended install: wipes disk 0, installs Pro, local account, skips the online-account screens |
| `glaze-setup.ps1` | First sign-in: guest tools, OpenSSH server (key only, groups by SID so any Windows language works), long paths, no sleep |
| `make-unattend-iso.sh` | Renders the above into `.build/glaze-unattend.iso` with the SSH public key and the guest tools installer |
| `create-vm.sh` | Creates the VM through UTM's AppleScript interface and presses the "boot from CD" key |
| `provision.ps1` | Developer tools (above) |
| `desktop.ps1` | Runs a command or takes a screenshot in the signed-in desktop session |
| `win.sh` | `ip`, `ssh`, `sync`, `run`, `fetch`, `provision`, `desktop`, `screenshot` |
