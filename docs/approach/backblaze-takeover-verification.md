# Verifying a Backblaze takeover (one-time, needs a person)

Glaze replaces the Backblaze app only once this run passes on a real account. It decides the
one open question (docs/protocol/capture-log.md §6–7): do files Glaze uploads appear in
Backblaze's restore tree, and do they restore byte-exact?

Use a **test computer slot** on the account, never the family Mac's live backup: Glaze
registers its own host (a new "computer" in the Backblaze dashboard), so the existing backup
is untouched. Remove the test computer from the dashboard afterwards.

## Result (2026-12-11): outcome A for stage 1

Run on a test account, not the family Mac's backup. After catalog publication landed
(`8a91054`), the Glaze test computer is listed in the dashboard (4,028 files / 1,549 MB, latest
upload today) and its files appear in View/Restore Files. A file Glaze uploaded,
`small/catalog-check.txt`, downloaded from the web restore byte-identical to the original
(43 B, SHA-1 `c7b72ff78c77de12c00dec0335702cd10bd73174`). The full list of production checks
and what is still open is in
[protocol-parity.md](protocol-parity.md#production-results-2026-12-11).

The round trip back to the official client passed (P13 there), and the official Restore App
restores a Glaze upload byte for byte (P16). Still to do before the Backblaze app can be
uninstalled anywhere: the stage 2 matrix below, the 30-day re-check (due 2027-01-10) and
licensing.

## Steps (about 20 minutes, plus Backblaze's restore preparation time)

1. Build: `cargo build --release -p bzclient`.
2. Make a known file:
   `mkdir -p ~/glaze-verify && head -c 300000 /dev/urandom > ~/glaze-verify/known.bin && shasum ~/glaze-verify/known.bin`.
3. Sign in to Backblaze as a separate backup (you type the password and 2FA code yourself):
   `bzclient --profile bb-verify signin --server production --email <account email>`.
4. Upload it: `bzclient --profile bb-verify backup ~/glaze-verify`. Expect
   `1 batch(es) accepted`. That is transport acceptance only.
5. Wait for the next `sync_host_info`/state upload cycle (run `bzclient --profile bb-verify backup`
   again after 15 minutes). Then, at secure.backblaze.com → View/Restore Files, select the new
   computer (named `<12hex>_<date>`).
6. Record what you see:
   - **A.** The computer is listed and `known.bin` appears in the tree. Restore it (ZIP), then
     compare `shasum`. A match means takeover is verified for unencrypted-key accounts.
   - **B.** The computer is listed but the tree is empty. Catalog publication (`bz_done` via
     `upload_bzcomb`) is required. This is the expected outcome today; it becomes engineering
     work against the capture-log §6 container shape.
   - **C.** The computer isn't listed. Registration or licensing differs; capture the
     `bzclient status` output.
7. Paste the outcome (A/B/C, plus `bzclient --profile bb-verify status` output) into
   `docs/protocol/capture-log.md` as a new dated section.

## Stage 2: full matrix (only after outcome A)

One small file proves the path works, not that a whole Mac restores. Before anyone uninstalls
the Backblaze app, repeat with a richer tree in `~/glaze-verify` and record a row per case:

| Case | How to make it | Pass when |
|---|---|---|
| Multi-chunk file | `head -c 120000000 /dev/urandom > big.bin` (spans several chunks) | ZIP restore `shasum` matches |
| Many files | 2,000 small files in nested folders | file count and a `shasum` of a sorted listing match |
| Names | non-ASCII (`Ģimene ģ.txt`, emoji), spaces, very long name | names restore unchanged |
| Changed file | edit a file, run backup, wait a cycle | the newest version restores; the dashboard shows both versions if it offers history |
| Deleted file | delete one, run backup, wait a cycle | it is still restorable inside Backblaze's retention window |
| Version ageing | after the 30-day recheck, look at the history of the "Changed file" case | record whether the older version is gone or still listed. Glaze uploads every version of a path under the same fileIds, as the stock client does, and keeps a local `bz_done` but doesn't publish it, and Backblaze is reported to age versions out by fileId from that log ([spec §4](../protocol/spec.md#server-side-consumers-of-the-catalog-reported)). Neither result fails the check; it settles how index retention handles this destination |
| Later pass | add files a day later | they appear without re-uploading old ones |
| Other Mac's view | look at the family Mac's existing computer in the dashboard | untouched; nothing removed |

Then **repeat the restore checks after 30 days** to confirm the test computer does not
go stale, expire, or lose files while only Glaze uploads to it.

Also check before uninstalling:
- **Licensing:** whether the test computer counts as an extra paid licence, and whether the
  family Mac's licence can be moved to the Glaze host. Without that, uninstalling the
  Backblaze app ends the paid backup.
- **Encrypted-key accounts:** outcome A only covers accounts without a private encryption key.
  If the account uses one, the takeover is out of scope.

## What happens after each outcome

- **A, then the stage 2 matrix passes, including the 30-day re-check and licensing:**
  the menu bar app can drop the "Running alongside Backblaze" banner for that destination,
  and the Backblaze app can be uninstalled on the family Mac. Outcome A alone is not enough.
- **B / C:** keep the Backblaze app as the protector. For a faster client today, point Glaze
  at your own glaze server (fully verified), and keep Backblaze running at its lowest
  setting, or remove it once the glaze-server backup has a verified restore.
