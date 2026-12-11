# How other backup clients handle exclusions

Surveyed 2026-12-11 from official docs, project repositories and one project forum. Screenshots are
linked from their publishers, not copied into this repository, so a link can break.

## Should Glaze support JavaScript-style globs?

**Done the same day:** the proposal below is implemented. See
[exclude-rules.md](../approach/exclude-rules.md). "Glaze today" describes the behaviour before it.

**Yes: the common behaviour that JavaScript globs and `.gitignore` share.** Glaze already takes
globs (`--exclude`, built on Rust's `globset`), but they behave differently. No JavaScript library
is needed; it is a matter of how `globset` is set up.

| Pattern | JavaScript / gitignore users expect | Glaze today (tested) |
|---|---|---|
| `*.mkv` | those files at any depth (gitignore; minimatch needs `matchBase`) | same |
| `build` | the folder `build` at any depth | **matches nothing** |
| `build/**` | what is inside `build` | **matches nothing**; needs `**/build/**` |
| `photos/*.jpg` | files directly in `photos` | **also matches `photos/raw/d.jpg`**: `*` crosses `/` |
| `*.{jpg,cr2}` | both types | same |
| `+(a\|b).txt`, `!(a).txt` | extglob (minimatch, picomatch) | **matches nothing, no error** |

Proposed:

1. `*` and `?` stop at `/`; `**` crosses it.
2. A pattern that doesn't start with `/` matches at any depth.
3. A pattern that matches a folder skips everything in it.
4. `{a,b}` and `[abc]` as now. Reject extglob with an error instead of ignoring it.
5. `!` keeps its current meaning: it overrides a default, never a fixed rule.

Matching stays case-insensitive.

## GUI clients

| Client | How you add a rule | Defaults | Preview |
|---|---|---|---|
| Backblaze | folder picker, comma-separated extensions, size limit; XML for custom rules | folders locked, extensions editable, Restore Defaults | none documented |
| Arq 7 | folder tree, wildcard or regex rules | none documented | none documented |
| Time Machine | file picker or drag and drop; no patterns | system files skipped automatically | none documented |
| CrashPlan | extensions, file names or regex | exist | none found |
| Duplicati | source tree, filters (path, glob, regex), size limit | named groups, opt-in | unconfirmed |
| KopiaUI | multiline gitignore-like list | inherited policy, shown as "Defined" and "Effective" | Estimate button |
| Vorta (Borg) | patterns, raw text, marker files | presets, toggled one by one | lists the resulting patterns |
| Backrest (restic) | repeatable text fields | none seen | none seen |
| Carbon Copy Cloner | checkbox tree plus rsync-style rules | some are checkboxes | Preview and sizes |

Arq, Time Machine and CrashPlan had no screenshot of the exclusion screen we could verify.

### Backblaze

[Mac docs](https://www.backblaze.com/computer-backup/docs/configure-exclusions-mac) ·
[Windows docs](https://www.backblaze.com/computer-backup/docs/configure-exclusions-windows)

![Backblaze for Mac: Exclusions tab with locked default folders, a file type box and a size limit](https://cdn.us.document360.io/4a1ee68b-0844-4b9f-bda3-1d5ece0c115a/Images/Documentation/image-1710278696916.png)

![Backblaze for Windows: excluded path list, Restore Defaults, a file type box and a size limit](https://cdn.us.document360.io/4a1ee68b-0844-4b9f-bda3-1d5ece0c115a/Images/Documentation/image-1710276332611.png)

The docs also say excluded files are deleted from the server after 30 days. That bears on an open
question in [the spec](../protocol/spec.md) and needs a capture to confirm.

### Carbon Copy Cloner

[Task filter docs](https://bombich.com/en/kb/ccc/6/excluding-files-and-folders-from-backup-task)

![Carbon Copy Cloner: checkbox tree with size on source and amount to copy, excluded items struck through](https://bombich.com/img/kb/ccc6/en/advanced-settings/task_filter.jpg)

![Carbon Copy Cloner: a custom rule with its include or exclude menu](https://bombich.com/img/kb/ccc6/en/advanced-settings/custom_filter_descend_into_bundles.jpg)

### Duplicati

[Filter docs](https://docs.duplicati.com/security-and-secrets/filters-in-duplicati)

![Duplicati: folder tree beside Paths, Filters and Exclude panels](https://2363712449-files.gitbook.io/~/files/v0/b/gitbook-x-prod.appspot.com/o/spaces%2F7cMJiGuXy340g9NzpxLY%2Fuploads%2Fgit-blob-76fda38899d18cf8a0653cacd357c6a735eb8dc7%2Fsetup-backup-source-data-light.png?alt=media)

### KopiaUI

[Forum thread](https://kopia.discourse.group/t/ignore-files-section-in-kopia-ui-policies/3606)

![KopiaUI: ignore files setting with Defined and Effective boxes](https://global.discourse-cdn.com/free1/uploads/kopia/original/2X/8/84dd7d6cac5b57e2f90d92721d9997326ca18b41.png)

### Vorta

[Pull request that added the dialog](https://github.com/borgbase/vorta/pull/2209)

![Vorta: exclusion dialog with Custom, Presets, Raw, Exclude If Present and Preview tabs](https://github.com/user-attachments/assets/211a8f51-75ee-4736-b598-d1cd542d570b)

### Backrest

[Repository](https://github.com/garethgeorge/backrest). Only the "Excludes" heading is visible in
the published screenshot.

![Backrest: Add Plan dialog](https://f000.backblazeb2.com/file/gshare/screenshots/backrest-1.11.1-add-plan.png)

## Command-line tools

| Tool | `*` crosses `/` | Bare name matches at any depth | Re-include | Which rule wins | Also excludes by | Test a rule with |
|---|---|---|---|---|---|---|
| [gitignore](https://git-scm.com/docs/gitignore) | no | yes | `!` | last | per-folder files | `git check-ignore -v` |
| [restic](https://restic.readthedocs.io/en/stable/040_backup.html) | no | yes | `!` | later `!` cancels | size, marker files | `--dry-run -vv` |
| [Borg](https://borgbackup.readthedocs.io/en/stable/usage/help.html) | default style yes, `sh:` no | with `*` | `+` | first | regex, marker files | `--list --dry-run` |
| [Kopia](https://kopia.io/docs/advanced/kopiaignore/) | not documented | yes | `!` | not documented | size, cache folders | `snapshot estimate` |
| [Duplicacy](https://forum.duplicacy.com/t/filters-include-exclude-patterns/1089) | yes | with leading `*` | `+` | first | regex | `-enum-only` |
| [rclone](https://rclone.org/filtering/) | no | yes | `+` | first | regex, size, marker files | `--dry-run -vv` |
| [Syncthing](https://docs.syncthing.net/users/ignoring.html) | no | yes | `!` | first | included files | not found |

Libraries: [minimatch](https://github.com/isaacs/minimatch) and
[picomatch](https://github.com/micromatch/picomatch) keep `*` within one folder and support
extglob. [`globset`](https://docs.rs/globset/latest/globset/struct.GlobBuilder.html) lets `*`
cross `/` unless `literal_separator` is on.

## Ideas for the Glaze pane

- **Show the effect before saving**, in files and bytes (Carbon Copy Cloner, Kopia).
- **Named groups you can switch off** (Vorta, Duplicati). The mock already does this.
- **One list with locked defaults visible** (Backblaze). The mock already does this.
- **A folder picker** next to the text field, so most people never write a pattern.
