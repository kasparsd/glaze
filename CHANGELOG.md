# Changelog

What changed in Glaze for the people who use it, newest first. Each release's section is what
people read before they install it (Settings › Updates, and the GitHub release page), and what
they see after the update. Write it like an App Store "What's New":

- Start with a sentence or two on what this release means for them.
- Then a short list of changes, written as what they can now do or what no longer goes wrong.
  Prefix an item with **Fixed:** or **Important:** where it helps; you don't need a label on
  every line.
- For a long release, group items under `###` subheadings.
- Plain words. No internal names, ticket numbers or file paths. Never say "backed up" for an
  upload to Backblaze (docs/approach/macos-app.md).

Each release starts with `## <version> — <date>`; Glaze reads paragraphs, `-` lists, `###`
subheadings and inline bold, italics, code and links (`apps/glaze-macos/Sources/GlazeCore/Changelog.swift`).
Add changes under `## Unreleased` as they land, and rename it to the version when you release:
`scripts/release-update.sh` refuses a version without notes.

## Unreleased

Glaze now updates itself, and shows you what changed before you install.

- Settings › Updates is where updates live: the notes for a new version, Install and Relaunch,
  and Release Notes… for everything so far. Check for Updates… in the menu opens it.
- Backups switch to the new version on their own, after finishing what they're doing.
- Large first uploads are faster: Glaze now sends up to four batches at once, as the Backblaze app
  does, instead of one at a time.

## 0.1.0 — 2026-12-12

The first test release of Glaze for Mac, a replacement for the Backblaze app.

- Take over from the Backblaze app: Glaze carries on uploading the same folders to the same
  Backblaze account.
- Or back up to your own Glaze server, with a recovery key only you hold.
- Restore Files… browses everything Glaze uploaded, including earlier versions and files you
  deleted.
- The menu bar shows at a glance whether your files are safe, and what needs attention.
