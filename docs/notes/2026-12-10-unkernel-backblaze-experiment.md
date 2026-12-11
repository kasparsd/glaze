# Running the Windows Backblaze installer in unkernel

2026-12-10. An experiment, not a supported path. No Backblaze account was used or signed in.

## Question

Can the official Windows client run on an Apple Silicon Mac with no Windows and no VM?

[unkernel](https://github.com/pithings/unkernel) is a Linux kernel compiled to WebAssembly.
It runs unmodified arm64 Linux programs, and runs here under Node. The stack:

```
Backblaze (x86-64 Windows) → Wine 10.0 → box64 0.3.4 → unkernel arm64 CPU → Wasm → macOS arm64
```

## Result so far

| Step | Result |
|---|---|
| Boot Debian 13.7 | Works |
| x86-64 Wine under box64 | Works: `wine cmd` reports Windows 10.0.19043 |
| `install_backblaze.exe` (64-bit) | Unpacks `bzinstall-win32-10.0.4.1081.msi`, then sits idle |
| `msiexec /i` on that MSI | Hangs at the `CheckVersions` custom action, which needs 32-bit support |
| MSI with box64 v0.4.4, Wine 11.0, Mono and a version manifest | **Installer window appears** |
| Sign-in, backup | Not tried |

## Reproduce

Versions: unkernel `0.3.0-261208-e33fa0c`, Node 26.15.0.

In an empty folder:

```bash
npm install --ignore-scripts unkernel
```

```bash
npx unkernel --distro debian --data data.img --mem 3072 --cpus 4 --user root
```

`--data` keeps installed packages between boots. Inside the guest:

```bash
dpkg --add-architecture amd64
apt-get update
apt-get install -y box64
apt-get install -y --no-install-recommends wine:amd64 wine64:amd64 winbind xvfb imagemagick msitools
```

Run Wine as the non-root `user`:

```bash
export WINEDLLOVERRIDES="mscoree,mshtml=" BOX64_LOG=0
box64 /usr/lib/wine/wine64 wineboot -u
box64 /usr/lib/wine/wine64 cmd /c ver
```

The installer is `https://www.backblaze.com/win32/install_backblaze.exe`
(36,557,880 bytes, SHA-256
`c580bf3ee65e5cc80f0cac447ac7017476ece05867fa7a61b85aecb4130c0709`).

For a GUI, start `Xvfb :1`, set `DISPLAY=:1`, and take screenshots with `import -window root`.

## Findings

- Installing Wine in the guest took about 2.5 minutes.
- The first `wineboot` logged `failed to open C:\windows\syswow64\rundll32.exe`, and the first
  installer run logged `Failed to start RpcSs service`. After a later `wineboot -u`,
  `services.exe` and `rpcss.exe` were running.
- Wine needs `ntlm_auth`, which is in Debian's `winbind` package and is skipped by
  `--no-install-recommends`.
- box64 logged missing symbols for GStreamer libraries and a missing `libcups.so.2`.
- `CheckVersions` is a DLL custom action (type 1, binary `CA1Binary`).

## Why it hangs

A trace (`WINEDEBUG=+msi,+process,+loaddll`) shows that right after calling `CheckVersions`,
`msiexec` starts `C:\windows\syswow64\msiexec.exe -Embedding`, the 32-bit helper that hosts
32-bit custom action DLLs. Nothing more happens, and the parent waits idle.

The likely cause is that this setup can't run 32-bit x86: only `wine:amd64` is installed, and
the first `wineboot` could not open `syswow64\rundll32.exe`.

Setting Wine to Windows 11 (`winecfg -v win11`, reports 10.0.22000) did not fix it.

## Trying newer WineHQ builds for 32-bit support

Packages from `dl.winehq.org` (Debian trixie), under box64 0.3.4. The guest disk needs more
than the default 4 GB: create it, then `truncate -s 16G` the image on the host.

| Build | Mode | Result |
|---|---|---|
| `wine-devel` 12.0-rc1 | with `i386-unix` (old WoW64) | Box32 can't load the 32-bit `ntdll.so`: missing `__time64` and similar symbols |
| `wine-devel` 12.0-rc1 | `i386-unix` removed (new WoW64) | Aborts: `set_mem_area_state: Assertion '!(size & granularity_mask)' failed` |
| `wine-stable` 11.0 | `i386-windows` only (new WoW64) | Needs `libunwind8:amd64`; then `wine client error:0: recvmsg: Connection reset by peer` while creating the prefix |

No 32-bit program has run yet, so the installer was not retried on these builds.

## What worked: the installer window appears

The Backblaze installer (`bzdoinstall.exe`) opens its sign-up window. Testing stopped there:
the next step accepts the license agreement and asks for an account.

The recipe, on top of the steps above:

1. A 16 GB data disk (boot once with `--data`, then `truncate -s 16G` the image on the host).
2. `wine-stable` 11.0 from `dl.winehq.org`: extract `wine-stable-amd64` and `wine-stable`, plus
   only `lib/wine/i386-windows` from `wine-stable-i386`. Without `i386-unix`, Wine uses new
   WoW64. Also install `libunwind8:amd64`.
3. box64 v0.4.4 with `-DARM_DYNAREC=ON -DBOX32=ON`. Debian's 0.3.4 doesn't work. Building it
   in a `debian:trixie` arm64 Docker container takes about two minutes; copy the binary in.
4. Wine Gecko 2.47.4 (x86 and x86_64) in `/opt/wine-stable/share/wine/gecko/`.
5. Wine Mono 10.4.1: `CheckVersions` is a .NET custom action.
6. `winecfg -v win11`, and a `rundll32.exe.manifest` in `system32` and `syswow64` declaring
   `supportedOS` `{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}` (Windows 10). Without it the check
   sees Windows 6.2 and refuses to install.
7. Run the unpacked MSI with `msiexec /i`. The `install_backblaze.exe` wrapper still sits idle.

## Not yet tested

- Completing the install, signing in and uploading.
- The installer window renders only partly. Installing `fonts-liberation` and `fonts-wine`
  completed the license text, but the Install Now button and the license URL never appear,
  even after mouse movement and moving the window. Cause unknown.
- `bztransmit.exe` (the uploader), run during setup, crashes with unhandled exception
  `c0000409`.
- The browser build of unkernel. Networking there goes through a Wisp proxy or Tailscale.

## Relevance to Glaze

Little for protocol captures: it is slow to set up, and Wine can differ from real Windows, so
anything observed here needs confirming on Windows before Glaze copies it.
