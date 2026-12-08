# Can the iOS app back up the whole iPhone, and iCloud?

Short answer: **not from the phone alone, but yes through the computer.** The protocol
doesn't stop an iPhone from uploading. The limits are iOS sandboxing, background
execution and licensing. Recommendation at the end.

## What the protocol allows (from `docs/protocol/`)

- **Uploading is platform-neutral.** A host is a self-generated `hguid` registered with
  `at_install_time_add_host`. After that, `sync_host_info` mints write tokens with no
  user secret, so a registered device keeps uploading without repeating 2FA (spec §5).
  Nothing in the captured flow is tied to macOS or Windows. An iPhone could register and
  upload `bz_many_files_2` batches.
- **Each host claims a licence.** Registration consumed "the account's unused license"
  (capture log §1–2). A phone registered as a host would take a computer licence.
  Whether Backblaze checks the host's OS, or minds a phone as a host, is **untested**.
- **Restore** works on the client token apart from *creating* the job, which is a
  website action (spec §6, capture log §8d). The iOS app can therefore list prepared
  restores, download and unzip them, but it has to send the person to backblaze.com to
  start one. Capturing the web *Create Restore* request once would remove that step.
- **Confidentiality.** Glaze uses client-held keys (spec §4). Backblaze's web restore can
  decrypt default-account uploads server-side (capture log §8b). Whether it can decrypt
  content Glaze encrypted with its own key is worth confirming before the restore UX
  promises both paths.

## What iOS allows

| Data | Readable by a third-party app? | How |
|---|---|---|
| Photos and videos, incl. iCloud Photos | Yes, with full library access | PhotoKit. Originals that only exist in iCloud download on request (network access allowed). |
| Files in iCloud Drive, On My iPhone, USB drives, other providers | Only folders the person picks | Document picker plus security-scoped bookmarks. Reads go through file coordination, which downloads cloud-only files. |
| Contacts, calendars | Yes, with permission | Contacts / EventKit. Export as vCard/ICS. |
| Other apps' data, Messages, Mail, Notes, Health, settings, Keychain | **No** | Only the system's own iCloud Backup or a computer backup gets these. |
| "The whole device" | **No** | Same as above. |

**Background time is the real constraint.** An app can't watch the filesystem or run
continuously. Options: `BGProcessingTask` (opportunistic, typically overnight while
charging), background `URLSession` uploads (the system finishes them after the app is
suspended, but each request body must already be a file on disk, which suits
pre-built `bz_many_files_2` batches), and continued-processing tasks for a run the
person started. A multi-hundred-GB photo library would take many nights.

## Ways to cover the iPhone and iCloud

1. **Through the computer (recommended).** Glaze on the Mac (or Windows with iCloud for
   Windows and the Apple Devices app) adds three sources:
   - **iCloud Photos**: full originals via PhotoKit on macOS, even with "Optimize Storage"
     on, downloaded within a disk budget and evicted after upload.
   - **iCloud Drive**: dataless (cloud-only) files materialised through file coordination
     within the same budget, instead of skipped or silently missing.
   - **iPhone backups**: the encrypted backups Finder makes over Wi-Fi in
     `~/Library/Application Support/MobileSync/Backup` (needs Full Disk Access). This is
     the only way to get apps, messages, settings and Health data, and it restores the
     whole phone.

   These use the computer's existing licence and its always-on power and network. Nothing
   new is needed in the protocol.
2. **Phone uploads directly (experimental).** The iPhone registers as its own host and
   backs up photos plus folders picked in Files, overnight while charging. Useful for
   people with no computer. Costs a licence, depends on Backblaze tolerating a phone host,
   and still can't capture the whole device.
3. **Phone sends to the Mac over the local network.** Avoids a second licence, but needs
   pairing, Mac disk space and both devices awake. It also overlaps heavily with option 1,
   which already gets the same photos via iCloud.

## Recommendation

Ship option 1 first. Most people's photos only live in iCloud, and the encrypted iPhone
backup on a Mac is the only route to "the whole phone". Keep the iOS app as the safety
net: status of every computer, a warning when the iPhone backup on the Mac gets old,
and restore. Treat option 2 as an experiment behind a flag. Run a live test first:
register a second host, check licence and billing behaviour, and check whether the host
type is visible or enforced.

The mocks (`apps/mocks`) show this: iCloud Photos, iCloud Drive and iPhone backups appear
under Folders & Drives on macOS and Windows; the iOS app has an experimental, off-by-default
"Back up this iPhone"; and a Mac's detail screen shows when the iPhone last backed up to it.

## Open questions to test

- Does registering a phone as a host consume a paid licence, and does the server accept it?
- Can Backblaze's web restore decrypt content Glaze encrypted with its own key, or do
  Glaze uploads only restore through Glaze?
- How long does a realistic photo library take using overnight background tasks only?
- Capture the web *Create Restore* request, so restores can start in the app.
