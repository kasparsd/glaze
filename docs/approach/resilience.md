# Resilience

A backup client must never lose track of data or corrupt its own state when something goes
wrong. The `resilience` and `chaos` e2e scenarios (see [e2e/README.md](../../e2e/README.md)) break
the client in realistic ways and check what is left. This page records what they found and what
they leave open. Nothing here changes what is uploaded to Backblaze, the per-batch stamps, the
retry policy or the `-` line shape.

## Invariants

After any crash or fault: the index opens and passes `integrity_check`; no fguid names two
batches with different stamps; no comb on the server is smaller than one it held before; nothing
the index calls uploaded is missing on the server. After one clean pass: every file on disk is
recorded as uploaded and has its chunk on the server, each day's comb on the server has the size
the client recorded, and a further pass sends nothing.

## Found and fixed

| Fault | What went wrong | Fix |
|---|---|---|
| A file that can be stat'ed but not opened (permission denied, a macOS privacy refusal) | Reported as "changed during upload" with no name, and counted in nothing health looks at, so the pass looked like a stale backup for no stated reason | `prepare` separates unreadable from changed; the pass records the path and the system's reason ([`Index::mark_unreadable`]), prints it, and health's `unreadable` condition names it. The file stays queued |
| A power cut leaves zero bytes at the end of a `bz_done` day file | `reconcile` refused it ("differs from the index; not touching it") for ever: the log fell behind the index and no later comb could be published | A tail made only of NUL bytes (never a line anyone wrote, no newline) is cut. Any other unexplained tail is still left alone |
| Two processes write `profile.json` at once (daemon and `backup`, or two `backup`s) | `write_private_file` used one temp name, so one rename failed with ENOENT and the pass aborted | The temp file has its own name per process and write |
| A pass dies after the pod accepted a batch and before the index recorded it | The batch's stamp reached the index only at commit. In a burst of small batches stamps run ahead of the clock, so a quick restart could reuse the stamp, and the pod refuses an fguid it holds | The stamp is noted in the index before the batch is sent |
| DNS failure, refused port, TLS error, reset | The message was reqwest's "error sending request for url" for all of them | The message carries the cause chain (`dns error: ...`, `Connection refused`, `invalid peer certificate: ...`) |

## Held up under test (no change needed)

kill -9 at every failpoint of a pass (scan, sealing, between accept and record, inside the index
transaction, between a comb's upload and its record) and at random moments; 500, 503, cut and lost
answers on every call a pass makes; a full SQLite index; a full `bz_done` volume; a read-only data
directory; files that grow, shrink, vanish or are replaced mid-read; a clock that ran ahead and
came back; a session that expired while the machine slept; pause and resume mid-batch; the
daemon killed and restarted; a second daemon; a manual `backup` during the daemon's pass.

## Open

- **Paths with a tab or newline.** They upload and the index records them, but a `bz_done` line
  cannot hold them, so Backblaze's catalog does not list them (health counts them under `bzdone`).
  How the official client writes such a path is unknown. A capture is needed before anything is
  written ([spec.md](../protocol/spec.md) section 3).
- **A backslash in a macOS file name.** `restore-account` reads it as a path separator, as it must
  for Windows paths, so such a file is not reachable by its path.
- **A permanently unreadable file** keeps the backup from counting a pass as complete (it stays
  queued, and health says why). Whether the official client treats such a file as done is unknown.
- **A request the server never answers** waits for the per-request timeout (300 s plus transfer
  time). The retry policy is the official client's and is not changed.
- **Clock jumps** are tested through the index (a mark left by a client whose clock ran ahead) and
  `Index::next_upload_stamp`, not by running the process on another clock.
- **Power loss** is simulated by what it leaves on disk (zero tail, half line), not by cutting
  power; `synchronous=NORMAL` can lose the last commits, which re-uploads, never loses.
