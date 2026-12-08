# Verifying a Backblaze takeover (one-time, needs a person)

Glaze replaces the Backblaze app only once this run passes on a real account. It decides the
one open question (docs/protocol/capture-log.md §6–7): do files Glaze uploads appear in
Backblaze's restore tree, and do they restore byte-exact?

Use a **test computer slot** on the account, never the family Mac's live backup: Glaze
registers its own host (a new "computer" in the Backblaze dashboard), so the existing backup
is untouched. Remove the test computer from the dashboard afterwards.

## Steps (about 20 minutes, plus Backblaze's restore preparation time)

1. Build: `cargo build --release -p bzclient`.
2. Make a known file:
   `mkdir -p ~/glaze-verify && head -c 300000 /dev/urandom > ~/glaze-verify/known.bin && shasum ~/glaze-verify/known.bin`.
3. Sign in to Backblaze as a separate backup (you type the password and 2FA code yourself):
   `bzclient --backup bb-verify signin --server production --email <account email>`.
4. Upload it: `bzclient --backup bb-verify backup ~/glaze-verify`. Expect
   `1 batch(es) accepted`. That is transport acceptance only.
5. Wait for the next `sync_host_info`/state upload cycle (run `bzclient --backup bb-verify backup`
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
7. Paste the outcome (A/B/C, plus `bzclient --backup bb-verify status` output) into
   `docs/protocol/capture-log.md` as a new dated section.

## What happens after each outcome

- **A:** the menu bar app drops the "Running alongside Backblaze" banner for that
  destination, and the Backblaze app can be uninstalled on the family Mac.
- **B / C:** keep the Backblaze app as the protector. For a faster client today, point Glaze
  at your own glaze server (fully verified), and keep Backblaze running at its lowest
  setting, or remove it once the glaze-server backup has a verified restore.
