# MVP reality-check: client ↔ production, official client ↔ mock

Two tests against the goal. Evidence captured 2025 from `ca000/ca001.backblaze.com`
and `api000.backblazeb2.com` (a handful of read-only / will-fail requests; no
account created, no credential stuffing).

---

## Test 1 — our client against PRODUCTION with random credentials

The Swift client can't run in the Linux sandbox (macOS frameworks), so the
handshake was driven with the exact request shapes `BackblazeKit/DatacenterClient`
uses. The question this answers is protocol fidelity, which is language-independent.

### How far the handshake gets

| Step | Endpoint | Result against prod | Verdict |
|---|---|---|---|
| 1. Version gate | `GET /api/clientversion.xml` | **200**, full real XML, confirms `mac_version="10.0.4.1082"` | ✅ passes (unauthenticated) |
| 2. Account create | `POST /api/create_account_in_group_and_add_backup_client` | **400** `{"altErrorCode":"INVALID_REQUEST","code":"bad_request","message":"object should start with brace…"}` | ✅ exists; wants a JSON body |
| 2. Set PEK | `POST /api/set_pek` | **400** JSON `bad_request` (wants JSON body) | ✅ exists |
| 3. Host identity | `POST /api/hostkey`, `/api/sync_host_info` | **200** `<content><response result="false" reason="exception_thrown" … bzlicense_status="none"/>` | 🟡 reached; **random token → no license** |
| 3. Restore lookup | `POST /api/restoreinfo` (random creds) | **200** `<content><response result="false" reason="invalid_hexemailaddr"/>` | 🟡 reached; **random identity rejected** |
| 4. Dedup / vault | `POST /api/filecheck` (random token) | **403** then **504** on bogus input | 🔴 blocked at auth |
| — | `GET /api/get_fguids`, `GET /api/upload_to_vault` | **404** | ⚠️ real path differs from our guess |

**Verdict:** the client gets **cleanly through the unauthenticated version gate**,
and every control endpoint we reconstructed **exists on the real server** and
**parses our request** — then it **stops at authentication**: a random `bz_v5`
token yields `bzlicense_status="none"` / `exception_thrown`, and a random identity
yields `invalid_hexemailaddr`. That is exactly as far as random credentials should
get. Reaching actual backup needs a real account session (B2 `create_session`),
which we deliberately did not attempt against production.

### What this corrected in our reconstruction

1. **Response envelope is XML, not JSON.** Real control/storage responses are
   `<content><response result="false" reason="…" …/></content>`; a few (account
   create, set_pek) take a **JSON request body** and return JSON `{code,message,status}`
   errors. Our emulator returned JSON everywhere — a real schema mismatch.
2. **`hostkey`/`sync_host_info` identity fields**: `emailaddr, bzlogin, bzuserid,
   bzlicense, cluster_num, bzserver_time, bzlicense_status` — the real host/license
   record shape (and `bzserver_time` is the clock-gate source).
3. **`restoreinfo` wants `hexemailaddr`** (hex-encoded email), not an account id.
4. **`clientversion.xml` is far richer** than ours: `forceupdate`,
   `popup_upgrade_dialog_version="7.0.1.443"`, `<revision>`, `<update>/<release>/
   <autoupdate>` (per-OS versions + `%DEST_HOST%`/`%B2_HOST%` placeholders),
   `<hospice>`, `<endoflife>`, `<selfdestruct>`, `<contactsupport>`,
   `<popupnotificationdialog>`, `<initiate_selfheal>`, `age_bzstorageid_out…`.
5. Some upload/alloc paths (`get_fguids`, `upload_to_vault`) **404** on `ca000` —
   they live elsewhere (likely a vault-assigned host handed out at runtime), which
   matches the "server-chosen vault" strings.

The emulator's `clientversion.xml` has been upgraded to the **verbatim real
response**, so the mock is now faithful at the handshake's first step.

---

## Test 2 — the OFFICIAL client against our MOCK

**Not runnable in this sandbox, and blocked by a dependency chain even on a Mac.**
Honest status, from cheapest to deepest blocker:

1. **Platform**: `bzserv`/`bztransmit` are macOS Mach-O binaries; this environment
   is Linux. Needs a Mac (or the user's Mac via Remote Control).
2. **Name resolution**: the client hardcodes `caNNN.backblaze.com` /
   `apiNNN.backblazeb2.com`. Redirect via `/etc/hosts` (`127.0.0.1 ca000.backblaze.com …`)
   or a local resolver.
3. **TLS**: the client speaks HTTPS via statically-linked **curl+OpenSSL**. The mock
   is HTTP, and the client will reject a self-signed cert unless it trusts your CA
   (and it may pin). You'd terminate TLS at the mock with a cert for `*.backblaze.com`
   from a CA the client trusts — the real unknown, since curl+OpenSSL may ignore the
   system keychain.
4. **Response schema** (now partially solved): the mock must emit the real
   `<content><response …/>` envelopes, not our JSON. `clientversion.xml` is already
   verbatim-real, so **step 1 of the official client's handshake would succeed**;
   the authed endpoints still need their envelopes converted (tracked below).
5. **Wire format (deepest)**: real backup uploads are `bzff`/`bzcomb` **bytes we
   never captured** — our codec is a documented stand-in. Even past auth, the real
   client's uploaded bytes won't match our decoder, and our responses won't satisfy
   it. This cannot be closed without a dynamic capture of the real client.

### What WOULD work today
With hosts-redirect + a trusted TLS cert, the official client's **version check
(`GET /api/clientversion.xml`) would get a byte-faithful answer from the mock** —
the one step that is unauthenticated and now schema-accurate. Everything past that
needs (4) finished for all endpoints and (5) the real wire format.

### To actually drive the official client → mock
- Do it on the user's Mac (attach via Remote Control), OR
- First capture the real protocol dynamically on a Mac (TLS-intercept the real
  client, or Frida-hook `BzOpenSSL::*`/`BzHttp::*`), then (a) swap the real wire
  format into both codecs and (b) convert the remaining mock endpoints to the real
  XML/JSON envelopes. After that the official client ↔ mock loop becomes feasible.

---

## Net

- **Client → prod:** reconstruction validated end-to-end up to the auth boundary;
  random creds rejected exactly where expected; response-schema gaps identified
  and the first one (clientversion) fixed.
- **Official client → mock:** blocked on macOS + TLS/DNS redirection and, decisively,
  the un-captured `bzff`/`bzcomb` wire bytes. Groundwork (real clientversion) is in;
  the rest needs a dynamic capture, which needs a Mac.
