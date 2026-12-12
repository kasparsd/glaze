# Updates

> **Draft for the website.** It describes how Glaze updates itself today, in the user's words.
> Lines marked **Open** need a decision or work before launch; the internal plan is
> [docs/approach/app-updates.md](../approach/app-updates.md). Keep this page in step with the
> app when either changes.

Glaze for Mac comes from our website rather than the Mac App Store, so it updates itself. It
uses Sparkle, the open-source updater many Mac apps use.

## You decide whether it checks

Glaze doesn't check for updates until you say so. The second time you open it, it asks whether
to check automatically. Your answer, and whether to also download and install updates on their
own, are the two switches in Glaze › Settings › Updates. You can change them any time, and
**Check Now** works whether they're on or off.

With automatic checks on, Glaze looks about once a day.

## What a check sends

A check downloads one file, the list of releases (the "appcast"), from Glaze's releases on
GitHub. Like any download, the request carries your IP address and an app identifier with Glaze's
version. GitHub sees that request; we don't run a server for it.

It sends nothing else: no system profile, no computer name, nothing about your backups, your
files, your Backblaze account or your license.

Glaze's update check never goes to Backblaze. (When you back up to Backblaze, Glaze sends
Backblaze the same client details Backblaze's own app sends, because that's part of how its
servers work. That isn't an update check and says nothing about Glaze.)

## How you know an update is genuine

Before anything installs, each update has to pass three checks:

1. **The list of releases is signed** with our update key. If anyone changed it, on GitHub or on
   the way to you, Glaze refuses it, so it can't show you false release notes or point to a
   different download.
2. **The download is signed** with the same key, and checked before it's unpacked.
3. **The app inside is signed with our Apple Developer ID** and notarized by Apple, and must come
   from the same developer as the copy you're running.

If any check fails, nothing installs.

**Open:** Developer ID signing and notarization aren't in place yet, and updates won't ship
until they are. Without them every update would also lose Glaze's Full Disk Access.

## Installing

Settings › Updates shows what's new before you install: the release notes, and **Skip This
Version**, **Later** or **Install and Relaunch**. Your backups keep running during the update,
and your folders, settings and recovery keys stay as they are. The background service that runs
your backups moves to the new version by itself.

Right after an update, Settings › Updates says what changed. Every release's notes are under
**Release Notes…**.

An update the release marks as important opens Settings › Updates on its own. Glaze never
installs anything without the switch for automatic installs on, or your click.

Going back to an older version isn't supported: a newer version may store backup information an
older one can't read.

## Other platforms

**Open:** Windows will use the same list of releases and signatures (through WinSparkle and a
signed installer); Linux will update through Flathub or your package manager rather than from
inside the app; the command-line `bzclient` on its own updates through Homebrew, apt/rpm or
winget. None of these ship yet.

## Contact

hello@psss.app
