# Changelog

What changed in Glaze for the people who use it, newest first. The app shows this file in
Settings › Updates, and each release's section is the update notice people read before they
install it. Write for them: what they can now do, what got fixed, what they need to know.

Format (`apps/glaze-macos/Sources/GlazeCore/Changelog.swift`): a `## <version> — <date>` heading,
an optional sentence or two, then one list item per change starting with **New:**, **Improved:**,
**Fixed:** or **Important:**. Add changes under `## Unreleased` as they land; the release script
renames it. Never say "backed up" for an upload to Backblaze (docs/approach/macos-app.md).

## Unreleased

- **New:** Glaze updates itself. Settings › Updates shows what changed before you install, and
  Check for Updates… is in the menu.
- **Improved:** After an update, backups switch to the new version on their own.

## 0.1.0 — 2026-12-12

The first test release of Glaze for Mac.

- **New:** Take over from the Backblaze app: Glaze carries on uploading the same folders to the
  same Backblaze account.
- **New:** Back up to your own Glaze server instead, with a recovery key only you hold.
- **New:** Restore Files… browses everything Glaze uploaded, including earlier versions and files
  you deleted.
- **New:** The menu bar shows at a glance whether your files are safe, and what needs attention.
