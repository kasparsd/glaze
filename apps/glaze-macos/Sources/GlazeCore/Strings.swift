import Foundation

/// Human wording. Everything the user reads is built here so it can be tested.
public enum Strings {
    public static let privacySettingsURL = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")!
    /// The menu's one-line hint, written for how this Mac's System Settings works.
    public static var fullDiskAccessHint: String { fullDiskAccessHint(.current) }
    public static func fullDiskAccessHint(_ flow: FullDiskAccess.Flow) -> String {
        switch flow {
        case .classic:
            return "In Privacy & Security → Full Disk Access, turn on Glaze. If Glaze isn't listed, click + and choose Glaze from Applications."
        case .chooseOrBypass:
            return "In Privacy & Security → Full Disk Access, click + and choose Glaze, then Bypass System Protections."
        }
    }

    // Full Disk Access, the setup page (docs/notes/2026-12-12-full-disk-access-onboarding.md).
    public static let accessTitle = "Allow Full Disk Access"
    public static let accessTitleAgain = "Glaze Needs Full Disk Access Again"
    public static let accessGrantedTitle = "Glaze Can Read All Your Files"
    public static let accessPartialTitle = "Glaze Can Read Some of Your Files"
    public static let accessIntroTakeover = "The Backblaze app has Full Disk Access. To read its backup and carry on uploading the same files, Glaze needs it too."
    public static func accessIntroFolders(backblaze: Bool) -> String {
        "Your folders include Mail, Photos and other places macOS protects. Glaze needs Full Disk Access to \(backblaze ? "upload" : "back up") them."
    }
    public static let accessIntroAgain = "macOS no longer lets Glaze read some of your files. This happens when the setting is turned off, or after Glaze is moved or replaced."
    public static let accessGrantedDetail = "Full Disk Access is on. Mail, Photos and your other protected files are included."
    public static func accessPartialDetail(_ refused: [String]) -> String {
        "macOS lets Glaze read only the folders you chose. To include \(list(refused)), allow Full Disk Access with Bypass System Protections."
    }
    public static let accessCantReadHeader = "Can’t Read Yet"
    public static let accessPlacesHeader = "Protected Places"
    public static let accessReadable = "Readable"
    public static let accessStepsHeader = "In System Settings"
    public static func accessSteps(_ flow: FullDiskAccess.Flow) -> [String] {
        switch flow {
        case .classic:
            return ["Click Open System Settings.",
                    "Turn on Glaze. If it isn’t in the list, click + and choose Glaze in Applications.",
                    "Use Touch ID or your password."]
        case .chooseOrBypass:
            return ["Click Open System Settings, then Full Disk Access.",
                    "Click + and choose Glaze.",
                    "Click Bypass System Protections, then OK for each kind of data.",
                    "Use Touch ID or your password."]
        }
    }
    public static func accessWhyBypass(takeover: Bool) -> String {
        "Choose Folders lets Glaze read only the folders you pick, so Mail, Photos and Messages would stay out\(takeover ? ", and the Backblaze app could read them all" : "")."
    }
    public static let accessQuitLater = "If System Settings offers to quit Glaze, choose Later. Glaze picks up the change by itself."
    public static let accessWaiting = "Waiting for Full Disk Access…"
    public static let accessRestarted = "Glaze restarted its background service, so there’s nothing to quit."
    public static let accessOpenSettings = "Open System Settings"
    public static let accessNotNow = "Not Now"
    /// Partly granted: carry on without the places still refused.
    public static let accessCarryOnPartial = "Continue Without Them"
    public static let accessMenuItem = "Allow Full Disk Access…"

    /// "Mail", "Mail and Photos", "Mail, Messages and Photos".
    public static func list(_ items: [String]) -> String {
        switch items.count {
        case 0: return ""
        case 1: return items[0]
        default: return items.dropLast().joined(separator: ", ") + " and " + items.last!
        }
    }

    /// Time zone for dates in the restore window; pinned in snapshots like the locale.
    public static var displayTimeZone: TimeZone {
        get { display.timeZone }
        set { display.timeZone = newValue }
    }

    /// Locale for numbers; the user's own, except in snapshots, which pin it so images are reproducible.
    public static var displayLocale: Locale {
        get { display.locale }
        set { display.locale = newValue }
    }

    /// Lock-guarded storage for the two settings above, so they are safe to read from any thread.
    private static let display = DisplaySettings()
    private final class DisplaySettings: @unchecked Sendable {
        private let lock = NSLock()
        private var _timeZone = TimeZone.current, _locale = Locale.current
        var timeZone: TimeZone {
            get { lock.lock(); defer { lock.unlock() }; return _timeZone }
            set { lock.lock(); defer { lock.unlock() }; _timeZone = newValue }
        }
        var locale: Locale {
            get { lock.lock(); defer { lock.unlock() }; return _locale }
            set { lock.lock(); defer { lock.unlock() }; _locale = newValue }
        }
    }

    /// 30345 -> "30,345" (the locale's grouping).
    public static func count(_ n: Int, locale: Locale = Strings.displayLocale) -> String {
        let f = NumberFormatter()
        f.numberStyle = .decimal
        f.locale = locale
        return f.string(from: NSNumber(value: n)) ?? String(n)
    }

    public static func plural(_ n: Int, _ one: String, _ many: String, locale: Locale = Strings.displayLocale) -> String {
        "\(count(n, locale: locale)) \(n == 1 ? one : many)"
    }

    // MARK: Setup

    public static let welcomeTitle = "Welcome to Glaze"
    public static let welcomeQuestion = "What would you like to do?"
    public static let backUpTitle = "Back Up This Computer"
    public static let backUpQuestion = "Where should Glaze keep your backup?"

    public static let notBuiltTitle = "This isn’t built yet"
    public static let notBuiltDetail = "For now, Glaze can only start a new backup."
    public static let welcomeIntro = "Glaze keeps a copy of your files in your Backblaze account or on your own server. You can also get files back from a backup you already have."

    /// A choice on the welcome screen: one line, as in Migration Assistant.
    public static func intentTitle(_ intent: SetupCoordinator.Intent, hasBackblazeApp: Bool) -> String {
        switch intent {
        case .takeover: return "Take over from the Backblaze app"
        case .backup: return hasBackblazeApp ? "Start a new backup" : "Back up this computer"
        case .restore: return "Restore files"
        case .replace: return "Replace a computer"
        }
    }

    public static let backblazeChoiceTitle = "Backblaze"
    public static let backblazeChoiceDetail = "Upload to your Backblaze Personal Backup account."
    /// Shown when the Backblaze app is installed: taking over is the usual way, this is the other one.
    public static let backblazeBesideDetail = "This starts a new backup beside the Backblaze app. To replace the app, go back and choose Take over."
    public static let backblazeLink = (title: "About Backblaze", url: URL(string: "https://www.backblaze.com/")!)
    public static let glazeChoiceDetail = "Back up to a server you or someone you trust runs. Only you hold the key to your files."
    public static let glazeLink = (title: "How to set one up", url: URL(string: "https://github.com/kasparsd/glaze/blob/main/docs/apps/server.md")!)
    public static let backgroundHint = "Glaze backs up in the background. Find it in the menu bar."
    public static let glazeChoiceTitle = "My Glaze server"
    public static let recoveryKeyExplanation = "Keep this somewhere safe, like a password manager. With your sign-in, it restores your files on a new Mac."
    /// The confirmation before removing a backup from this Mac.
    public static func removeBackupDetail(_ backup: BackupStatus) -> String {
        let verb = backup.isBackblaze ? "uploading" : "backing up"
        var text = "Glaze stops \(verb) these folders to \(backup.destinationName). Files already uploaded stay there."
        if backup.recovery == "ready" {
            text += " To get them back later you’ll need your sign-in and recovery key."
        } else if !backup.isBackblaze {
            text += " This backup has no recovery key, so you may not be able to get them back afterwards."
        }
        return text
    }

    /// The confirmation before taking one folder out of a backup (Settings › Backups).
    public static func folderSkipped(_ path: String) -> String {
        "“\((path as NSString).abbreviatingWithTildeInPath)” wasn’t added: Glaze always skips it, so nothing in it would be uploaded."
    }

    public static func folderCovered(_ path: String, by outer: String) -> String {
        "“\((path as NSString).abbreviatingWithTildeInPath)” is already covered by “\((outer as NSString).abbreviatingWithTildeInPath)”."
    }

    public static func removeFolderDetail(_ path: String, backup: BackupStatus) -> String {
        let verb = backup.isBackblaze ? "uploading" : "backing up"
        let name = (path as NSString).abbreviatingWithTildeInPath
        return "Glaze stops \(verb) “\(name)” to \(backup.destinationName). Files already uploaded stay there."
    }
    public static let foldersFooter = (backup: "Glaze backs up these folders. Changes apply to your next backup.",
                                       backblaze: "Glaze uploads these folders. Changes apply to the next upload.",
                                       lastFolder: "A backup needs at least one folder.")

    public static let saveKeyBeforeRemovingDetail = "Save it before removing this backup: without it you may not be able to get the uploaded files back. Choose Show Recovery Key… in the Glaze menu."
    public static let recoveryKeyNotSavedTitle = "Your recovery key hasn't been saved yet"
    public static let recoveryKeyNotSavedDetail = "Without it you can't restore your files on a new Mac. Cancel to go back to the key, or close now and find it under Show Recovery Key… in the Glaze menu until you've saved it."
    public static let newRecoveryKeyTitle = "Create a new recovery key?"
    public static let newRecoveryKeyDetail = "Your current recovery key will stop working as soon as the new one is created. The new key is shown once, so have somewhere ready to save it."
    public static let newRecoveryKeyDetailFirst = "This backup has no recovery key yet. The new key is shown once, so have somewhere ready to save it."
    public static let catalogRepublishPending = "The new key works, but Glaze couldn't update your backup's catalog yet. It will try again on the next backup."
    public static let updateGlazeNote = "This Mac's backup engine is newer than Glaze. Update Glaze to see everything."
    /// The menu's one-line version of `updateGlazeNote`.
    public static let updateGlazeMenuNote = "Update Glaze to see everything (Settings › Updates)"

    // MARK: License (docs/approach/licensing.md)

    /// The menu's one line while Glaze is unregistered.
    public static let licenseMenuItem = "Unregistered · Support Glaze…"
    /// The row label for the buyer's address in Settings › License.
    public static let licenseEmailLabel = "Email"
    public static let licenseUnregisteredTitle = "Unregistered"
    public static let licenseUnregisteredDetail = "Glaze works fully without a license. A supporter license pays for its development and removes this note."
    public static let licensePlanPersonal = "Personal, $9 a year"
    public static let licensePlanFamily = "Family, $18 a year"
    public static let licenseEnterPlaceholder = "Paste your license"
    public static let licenseCheckFailed = "Couldn’t reach the license server. Your license is unchanged."
    /// The server answered, but doesn't know the license (HTTP 4xx such as 404, 400).
    public static let licenseCheckRejected = "The license server doesn’t know this license. Your license is unchanged."
    /// The server sent a license this version can't use (another key, a newer format).
    public static let licenseCheckUnusable = "The license server sent a license this version of Glaze can’t use. Your license is unchanged. Updating Glaze may help."
    /// After Check License with nothing newer: "Up to date. Paid through 20 December 2027."
    public static func licenseUpToDate(_ day: String) -> String { "Up to date. Paid through \(licenseDate(day))." }
    /// After Check License found a newer license.
    public static func licenseRenewed(_ day: String) -> String { "License renewed through \(licenseDate(day))." }
    /// After a `glaze://license` link was added at once.
    public static let licenseAddedFromLink = "License added from the link you opened."

    /// "Family": the plan id with a capital.
    public static func licensePlanName(_ plan: String) -> String { plan.prefix(1).uppercased() + plan.dropFirst() }

    /// "20 December 2027", always in UTC and English so a license reads the same everywhere.
    public static func licenseDate(_ day: String) -> String {
        guard let date = LicenseDay.date(from: day) else { return day }
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        f.timeZone = TimeZone(identifier: "UTC")
        f.dateFormat = "d MMMM yyyy"
        return f.string(from: date)
    }

    public static let licensePaidThroughLabel = "Paid through"

    /// "20 December 2027 · 12 months left". A license says how long is paid for, not whether the
    /// subscription renews, so this never promises a renewal. A day in the past is the grace period.
    public static func licensePaidThrough(_ day: String, now: Date) -> String {
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC")!
        let end = LicenseDay.date(from: day)
        let today = LicenseDay.date(from: LicenseDay.string(from: now))
        guard let end, let today, let days = utc.dateComponents([.day], from: today, to: end).day else { return licenseDate(day) }
        let left: String
        switch days {
        case ..<(-1): left = "\(-days) days ago"
        case -1: left = "yesterday"
        case 0: left = "ends today"
        case 1: left = "1 day left"
        case 2...60: left = "\(days) days left"
        default: left = "\(utc.dateComponents([.month], from: today, to: end).month ?? days / 30) months left"
        }
        return "\(licenseDate(day)) · \(left)"
    }

    public static func licenseStatusTitle(_ state: LicenseState) -> String {
        switch state {
        case .unregistered: return licenseUnregisteredTitle
        case .supporter: return "Supporter license"
        case .ended: return "Supporter license ended"
        case .otherApp: return "This license is for another app"
        case .notValid: return "This license can’t be read"
        }
    }

    public static func licenseStatusDetail(_ state: LicenseState) -> String {
        switch state {
        case .unregistered: return licenseUnregisteredDetail
        case .supporter(let p):
            // The plan and the name are optional in a token. The date has its own row (Paid through).
            let parts = [p.plan.map(licensePlanName), p.to?.trimmingCharacters(in: .whitespacesAndNewlines)]
                .compactMap { $0 }.filter { !$0.isEmpty }
            return parts.isEmpty ? "Thank you for supporting Glaze." : parts.joined(separator: " · ")
        case .ended(let p): return "It ran until \(licenseDate(p.pt)). Renewing removes the Unregistered note again."
        case .otherApp: return "It doesn’t cover Glaze, so Glaze stays unregistered. Nothing else changes."
        case .notValid(let failure): return licenseFailureReason(failure)
        }
    }

    public static func licenseFailureReason(_ failure: LicenseFailure) -> String {
        switch failure {
        case .malformed: return "The text isn’t a complete license. Copy all of it, from PSS1 to the end."
        case .unsupportedVersion: return "This license uses a newer format than this version of Glaze. Update Glaze."
        case .unknownKey: return "This version of Glaze doesn’t know the key that signed it. Update Glaze."
        case .badSignature: return "The signature doesn’t match, so the text may have been changed or cut short."
        }
    }

    /// Why Add License refused a token.
    public static func licenseEntryError(_ error: LicenseEntryError) -> String {
        switch error {
        case .invalid(let failure): return licenseFailureReason(failure)
        case .notForThisApp: return "This license is for another app. It doesn’t cover Glaze, so it wasn’t added."
        case .cantSave: return "Glaze couldn’t save the license on this Mac."
        }
    }

    /// Under the License field after a `glaze://license` link put its text there while another valid
    /// license is stored. With none (or one that doesn't count) the link is added at once.
    public static let licenseLinkReplaceNote = "From the license link you opened. Add it to replace the current license?"

    // MARK: Updates (docs/approach/app-updates.md)

    public static let daemonRestartedAfterUpdate = "Backups now run the updated Glaze"
    /// System Settings › Login Items & Extensions is open when this shows.
    public static let loginItemNeedsApproval = "Turn on Glaze in Login Items & Extensions so backups can run in the background."
    /// macOS refused the app's background item, so the daemon runs the older way.
    public static func loginItemNotRegistered(_ why: String) -> String {
        "Backups are running, but macOS didn’t accept Glaze’s background item (\(why)). Choose Start Glaze Backups to try again."
    }
    public static let updatesUnavailableInBuild = "This build of Glaze doesn't check for updates."
    public static let updateReassurance = "Backups keep running during the update. Your folders, settings and recovery keys stay as they are."
    public static let updatesPermissionDetail = "Glaze looks for a new version about once a day and asks before installing anything. The check goes only to Glaze's own releases and sends the app's version, nothing about your backups. You can change this in Settings › Updates."
    public static let updatesFooter = "Glaze checks about once a day and asks before installing, unless you turn on automatic installs. Every update must carry the developer's signature, or it isn't installed. Checks go only to Glaze's own releases and send the app's version, nothing about your backups."
    public static let backupFinishedAction = "Backup finished"
    public static let uploadFinishedAction = "Upload finished"

    public static let newRecoveryKeyExplanation = "Your previous recovery key no longer works. Keep this one somewhere safe, like a password manager."

    /// The text file behind "Save as Text…". Only written where the user picks.
    public static func recoveryKeyFileContents(key: String, backup: String?, server: String?) -> String {
        var lines = ["Glaze recovery key", ""]
        if let backup { lines.append("Backup: \(backup)") }
        if let server { lines.append("Server: \(server)") }
        lines += ["Key: \(key)", "",
                  "With your sign-in, this key restores your files on a new Mac.",
                  "Keep it somewhere safe, away from the Mac it protects."]
        return lines.joined(separator: "\n") + "\n"
    }

    /// What the store says after Back Up Now: never "Backup" for a Backblaze upload.
    public static func backUpNowFinished(anyBackblaze: Bool) -> String {
        anyBackblaze ? uploadFinishedAction : backupFinishedAction
    }
    // Taking over from the Backblaze app.
    public static let takeoverTitle = "Take Over from the Backblaze App"
    public static let takeoverIntro = "No sign-in needed. Glaze reads the backup already on this Mac and carries it on."
    public static let takeoverStepCheck = "Check the existing backup"
    public static let takeoverStepCheckDetail = "Glaze only reads it. Nothing changes yet."
    public static let takeoverStepQuit = "Stop the Backblaze app"
    public static let takeoverStepQuitDetail = "Quit it and turn off its login item. Only one app can run this backup."
    public static let takeoverStepCarryOn = "Take over"
    public static let takeoverStepCarryOnDetail = "Files already uploaded aren’t sent again."
    public static let takeoverChecking = "Reading the backup…"
    public static let takeoverApplying = "Taking over…"
    public static let takeoverStillRunning = "The Backblaze app is still running. Quit it and turn off its login item, then try again."
    public static let takeoverNoAccess = "Glaze can’t read the Backblaze app’s files. Give Glaze Full Disk Access, then try again."
    public static let takeoverNotFound = "Glaze couldn’t find the Backblaze app’s backup on this Mac."
    public static let takeoverNothingThere = "The Backblaze app hasn’t uploaded anything yet, so there’s nothing to take over. Go back and start a new backup."
    public static let takeoverFailed = "Glaze couldn’t take over this backup."
    public static let takeoverFoldersDetail = "Files Backblaze already has aren’t sent again. Your whole home folder is a good start."
    public static let takeoverDoneDetail = "Glaze has taken over from the Backblaze app and uploads this backup now. Keep that app closed."

    /// "12,345 files, 4 GB".
    public static func filesAndSize(_ files: Int, _ bytes: Int64) -> String {
        let n = "\(count(files)) \(files == 1 ? "file" : "files")"
        return files == 0 ? n : "\(n), \(ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file))"
    }

    public static let setupDoneDetailBackblaze = "Glaze uploads these folders to your Backblaze account."

    public static func challengePrompt(_ type: String) -> String {
        switch type {
        case "password": return "Enter your password"
        case "totp": return "Enter the 6-digit code from your authenticator app"
        case "sms": return "We texted you a code"
        case "email": return "We emailed you a code"
        default: return "Enter your verification code"
        }
    }

    public static let badPassword = "That password didn't work. Please try again."
    public static let badCode = "That code didn't work. Please try again."
    public static let badTextedCode = "That code didn't work. Enter the new one we just texted you."

    /// Words for a rejected credential. The engine sends the server's JSON, e.g.
    /// `credential problem: {"type":"bad_password"}`.
    public static func friendlySigninError(_ message: String) -> String {
        let m = message.trimmingCharacters(in: .whitespacesAndNewlines)
        if m.hasPrefix("credential problem") {
            if m.contains("bad_password") { return badPassword }
            if m.contains("bad_code") { return badCode }
        }
        return m.isEmpty ? "Sign-in failed" : m
    }

    /// "ABCD-EFGH-IJKL-MNOP-QRST-UVWX" -> rows of groups for display.
    public static func recoveryKeyRows(_ key: String, perRow: Int? = nil) -> [[String]] {
        var groups = key.split(separator: "-").map(String.init)
        if groups.count == 1, let g = groups.first, g.count > 4 {
            groups = stride(from: 0, to: g.count, by: 4).map {
                String(g[g.index(g.startIndex, offsetBy: $0)..<g.index(g.startIndex, offsetBy: min($0 + 4, g.count))])
            }
        }
        // Balanced rows: 6 groups read as 3 + 3, not 4 + 2.
        let n = perRow ?? (groups.count <= 6 ? 3 : 4)
        return stride(from: 0, to: groups.count, by: n).map { Array(groups[$0..<min($0 + n, groups.count)]) }
    }

    /// "just now", "5 minutes ago", "yesterday", "3 days ago"...
    public static func relativeTime(from date: Date, now: Date = Date()) -> String {
        let s = Int(now.timeIntervalSince(date))
        if s < 60 { return "just now" }
        let m = s / 60
        if m < 60 { return m == 1 ? "1 minute ago" : "\(m) minutes ago" }
        let h = m / 60
        if h < 24 { return h == 1 ? "1 hour ago" : "\(h) hours ago" }
        let d = h / 24
        if d == 1 { return "yesterday" }
        if d < 30 { return "\(d) days ago" }
        let mo = d / 30
        if mo < 12 { return mo == 1 ? "1 month ago" : "\(mo) months ago" }
        let y = d / 365
        return y <= 1 ? "1 year ago" : "\(y) years ago"
    }

    public static func lastBackup(_ date: Date?, now: Date = Date()) -> String {
        guard let date else { return "Not backed up yet" }
        return "Backed up \(relativeTime(from: date, now: now))"
    }

    /// The calm line for an unplugged drive.
    public static func driveNotConnected(_ name: String) -> String {
        "\(name) not connected \u{2014} will back up when plugged in"
    }

    /// "Dec 3, 2026 at 2:02 PM".
    public static func dateTime(_ date: Date, locale: Locale = Strings.displayLocale, timeZone: TimeZone = Strings.displayTimeZone) -> String {
        let f = DateFormatter()
        f.locale = locale; f.timeZone = timeZone
        f.dateStyle = .medium; f.timeStyle = .short
        return f.string(from: date)
    }

    /// "Dec 3, 2026".
    public static func dateOnly(_ date: Date, locale: Locale = Strings.displayLocale, timeZone: TimeZone = Strings.displayTimeZone) -> String {
        let f = DateFormatter()
        f.locale = locale; f.timeZone = timeZone
        f.dateStyle = .medium; f.timeStyle = .none
        return f.string(from: date)
    }

    /// "1.2 MB", "84 KB", "100 bytes": decimal units like Finder, numbers in the display locale.
    public static func fileSize(_ bytes: Int64, locale: Locale = Strings.displayLocale) -> String {
        if bytes < 1000 { return plural(Int(bytes), "byte", "bytes", locale: locale) }
        let units = ["KB", "MB", "GB", "TB"]
        var value = Double(bytes) / 1000
        var unit = 0
        while value >= 1000, unit < units.count - 1 { value /= 1000; unit += 1 }
        let f = NumberFormatter()
        f.numberStyle = .decimal
        f.locale = locale
        f.maximumFractionDigits = unit == 0 ? 0 : 1
        f.minimumFractionDigits = 0
        return "\(f.string(from: NSNumber(value: value)) ?? String(Int(value))) \(units[unit])"
    }

    /// A menu item is one line: break long text into a few, ending in "…" if it still doesn't fit.
    public static func menuLines(_ text: String, width: Int = 56, maxLines: Int = 4) -> [String] {
        var lines: [String] = []
        for paragraph in text.split(whereSeparator: \.isNewline) {
            var line = ""
            for word in paragraph.split(separator: " ") {
                if line.isEmpty { line = String(word) }
                else if line.count + 1 + word.count <= width { line += " " + word }
                else { lines.append(line); line = String(word) }
            }
            if !line.isEmpty { lines.append(line) }
        }
        lines = lines.map { $0.count > width * 2 ? String($0.prefix(width * 2)) + "…" : $0 }
        guard lines.count > maxLines else { return lines }
        var kept = Array(lines.prefix(maxLines))
        kept[maxLines - 1] += "…"
        return kept
    }

    public static func filesLeft(_ n: Int) -> String { plural(n, "file", "files") + " left" }

    /// "~/Documents" style for display; the home folder shows as "Home folder".
    public static func folderDisplay(_ path: String, home: String = NSHomeDirectory()) -> String {
        if path == home { return "Home folder" }
        if path.hasPrefix(home + "/") { return "~" + path.dropFirst(home.count) }
        return path
    }
}

public extension OverallState {
    var headline: String {
        switch self {
        case .backedUp: return "Your files are backed up"
        case .backingUp: return "Backing up…"
        case .firstBackup: return "First backup in progress"
        case .paused: return "Backups are paused"
        case .uploadedToBackblaze: return "Uploaded to Backblaze"
        case .backedUpAndUploaded: return "Backed up to your server"
        case .needsFullDiskAccess: return "Glaze needs Full Disk Access"
        case .movedToAnotherMac: return "This backup belongs to another Mac"
        case .needsAttention: return "Needs attention"
        case .notSetUp: return "Glaze isn't set up yet"
        case .needsSetupFinish: return "Setup isn't finished"
        case .daemonStopped: return "Glaze backups are stopped"
        }
    }

    func detail(now: Date = Date()) -> String {
        switch self {
        case .backedUp(let d): return Strings.lastBackup(d, now: now)
        // The headline already says "Backing up…": the detail adds the count, not the same words.
        case .backingUp(let n): return n > 0 ? Strings.filesLeft(n) : "Looking for changes…"
        case .firstBackup(let n): return n > 0 ? Strings.filesLeft(n) : "Getting ready…"
        case .paused: return "Resume to keep your files protected"
        case .uploadedToBackblaze(let d):
            let when = d.map { "Uploaded \(Strings.relativeTime(from: $0, now: now))" } ?? "Nothing uploaded yet"
            return when
        case .backedUpAndUploaded(let server, let bb):
            let s = Strings.lastBackup(server, now: now)
            let u = bb.map { "Uploaded to Backblaze \(Strings.relativeTime(from: $0, now: now))" } ?? "Uploaded to Backblaze"
            return "\(s) · \(u)"
        case .needsFullDiskAccess: return "Some of your files can't be read yet"
        case .movedToAnotherMac: return "Take over this backup to back up this Mac"
        case .needsAttention(let reason): return reason
        case .notSetUp: return "Sign in to start your first backup"
        case .needsSetupFinish: return "Choose the folders to back up to start"
        case .daemonStopped: return "Backups are not running."
        }
    }

    /// SF Symbol. Each state has its own shape so status never relies on colour alone.
    var symbolName: String {
        switch self {
        case .backedUp: return "checkmark.circle.fill"
        case .backingUp: return "arrow.up.circle.fill"
        case .firstBackup: return "clock.arrow.circlepath"
        case .paused: return "pause.circle.fill"
        case .uploadedToBackblaze: return "info.circle.fill"
        case .backedUpAndUploaded: return "checkmark.icloud.fill"
        case .needsFullDiskAccess: return "lock.shield.fill"
        case .movedToAnotherMac: return "arrow.left.arrow.right.circle.fill"
        case .needsAttention: return "exclamationmark.triangle.fill"
        case .notSetUp: return "questionmark.circle.fill"
        case .needsSetupFinish: return "checklist"
        case .daemonStopped: return "icloud.slash.fill"
        }
    }

    var accessibilityLabel: String { "Glaze, \(headline)" }
}

public extension BackupStatus {
    func lastBackupText(now: Date = Date()) -> String { Strings.lastBackup(lastBackupDate, now: now) }

    /// "45 files waiting" or nil.
    var pendingText: String? { pending > 0 ? Strings.plural(pending, "file", "files") + " waiting" : nil }

    /// Unplugged drives that are still within the engine's grace period, as calm info lines. A drive
    /// that has been gone too long is a `drives` problem instead and isn't repeated here.
    var absentDriveTexts: [String] {
        let overdue = health.filter { $0.condition == "drives" }.compactMap(\.detail).joined(separator: " ")
        return absentSources.map(\.displayName)
            .filter { !overdue.contains($0) }
            .map(Strings.driveNotConnected)
    }

    var problemTexts: [String] { problems.map { $0.text(backblaze: isBackblaze) } }
    func problemTexts(daemonWorking: Bool) -> [String] {
        activeProblems(daemonWorking: daemonWorking).map { $0.text(backblaze: isBackblaze) }
    }

    /// Shown only for Backblaze destinations. Never suggests quitting Backblaze.
}
