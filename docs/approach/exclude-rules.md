# Exclusions

Glaze skips what the official Backblaze client skips, for every destination. The list is
`packages/bzengine/src/official_excludes.tsv`; `excludes.rs` applies it.

## Source

The files a **Windows** client wrote at install, captured on 2026-12-10 under Wine
(`captures/wine-20261210/bzdata/00-after-install.tgz`, not committed):

| Official file | What it holds | Tier in Glaze |
|---|---|---|
| `bzexcluderules_mandatory.xml` | path rules for Windows and macOS | fixed |
| `bzexcluderules_editable.xml` | path rules for Windows and macOS | editable |
| `bzinfo.xml`, `globalexcludes` | 44 file extensions | editable |

Rules for Windows XP and Mac OS X 10.5/10.6 are left out, as are duplicates. `bzinfo.xml` also
leaves some folders out of `C:\` (`bzdirfilter`); the fixed rules already cover them.

Linux has no official client. It gets the file types, plus two rules of Glaze's own:
`~/.cache` and `~/.local/share/Trash`.

## Changing what is skipped

`bzclient backup --exclude <glob>` skips more. A glob starting with `!` keeps files that an
editable rule would skip; it has no effect on a fixed rule or on another `--exclude`.

```bash
bzclient backup ~ --exclude node_modules --exclude '!*.dmg'
```

Patterns work like JavaScript and `.gitignore` globs, ignoring case:

| Pattern | Matches |
|---|---|
| `*.mkv` | those files at any depth |
| `build` | any file or folder called `build`, and everything in it |
| `build/` | folders called `build` only |
| `build/**` | everything inside any `build` folder |
| `photos/*.jpg` | files directly in a `photos` folder |
| `photos/**/*.jpg` | files anywhere under a `photos` folder |
| `*.{jpg,cr2}`, `[ab].txt`, `a?.txt` | alternatives, one of a set, any one character |
| `/Users/me/scratch` | that one path |

`*` and `?` never cross `/`. A pattern is matched against the full path, so `build` also matches
a folder of that name *above* the folder you back up. Extended globs (`!(a)`, `+(a|b)`) are an
error.

## What to know

- **System locations are skipped even when chosen.** On macOS everything under `/private`
  (including the temp folders) is a fixed rule, as are `/Library`, `/Applications` and `/opt`.
- **A file that becomes excluded stays in the backup.** Glaze does not record it as deleted. What
  the official client records is an open question (see [the spec](../protocol/spec.md)).

## Not verified

- **The macOS client's default file types.** Only the Windows list has been captured, and Glaze
  uses it everywhere. Check `bzinfo.xml` on a fresh Mac install.
- **External drives on macOS.** The rule files say every rule applies to every volume, so Glaze
  also matches "starts with" from the top of `/Volumes/<name>/`.
- **Settings of an existing install.** Glaze does not read a user's edited rules or file types
  from the official client when it takes over.
