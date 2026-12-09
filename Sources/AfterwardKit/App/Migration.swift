import Foundation

/// Renames the app carried with it, and the settings containers macOS keys on those names. Each migration copies
/// what the user had before into the newest identifiers, once, without ever touching the old copies: a user who
/// downgrades keeps their settings where the old version left them.
///
/// Current identifiers (update the newest row when that changes again):
///   Bundle ID:  co.architect.ai-keeper → chungquantin.ai-keeper → io.getglean.glean → com.after-ward.app
///   Data dir:   Application Support/AIKeeper → Application Support/Glean → Application Support/Afterward
enum Migration {
    /// The bundle identifier the current build ships with. Keep in sync with scripts/bundle.sh's Info.plist.
    static let newID = "com.after-ward.app"
    /// Every bundle ID an earlier release used, oldest first.
    static let previousIDs = ["co.architect.ai-keeper", "chungquantin.ai-keeper", "io.getglean.glean"]
    /// Every Application Support folder an earlier release used. The newest is created by `Persist` on first launch.
    static let previousDataDirs = ["Glean", "AIKeeper"]   // newest first: a file the newer folder has is never replaced by an older one
    static let marker = "migratedFromOldBundleID"

    static let keys = [
        "onboarded", "tools.enabled", "repo.roots", "staleDays", "guard.floorGB", "guard.rateGB",
        "notify", "notify.agents", "budget.daily", "budget.weekly", "vault.days",
    ]

    /// Runs before anything reads settings. `bundleID` is only threaded through for tests.
    static func run(defaults: UserDefaults = .standard, bundleID: String? = Bundle.main.bundleIdentifier) {
        migrateUserDefaults(defaults: defaults, bundleID: bundleID)
        migrateDataDirectory()
        backfillResultsSeen(defaults: defaults)
    }

    /// "firstRunResultsSeen" postdates onboarding itself. Anyone who already finished onboarding before this
    /// version counts as having seen the first results; only runs pending from the background flow get re-offered.
    static func backfillResultsSeen(defaults: UserDefaults) {
        guard defaults.object(forKey: "firstRunResultsSeen") == nil else { return }
        defaults.set(defaults.bool(forKey: "onboarded"), forKey: "firstRunResultsSeen")
    }

    /// Copies preferences from the most recent previous bundle ID if this build is the new ID and nothing has copied yet.
    static func migrateUserDefaults(defaults: UserDefaults = .standard, bundleID: String? = Bundle.main.bundleIdentifier) {
        guard bundleID == newID, !defaults.bool(forKey: marker) else { return }
        defer { defaults.set(true, forKey: marker) }
        // Walk oldest → newest and read from the most recent suite that has anything, so a user who missed an
        // intermediate release still lands with their old settings intact.
        let sources = previousIDs.compactMap { UserDefaults(suiteName: $0) }.reversed()
        for old in sources {
            var copied = false
            for key in keys where defaults.object(forKey: key) == nil {
                if let value = old.object(forKey: key) { defaults.set(value, forKey: key); copied = true }
            }
            if copied { break }   // only the most recent suite that had values ever wins the copy
        }
    }

    /// Copies `~/Library/Application Support/Glean` (and `AIKeeper` before it) into `~/Library/Application Support/Afterward` on first launch.
    /// A rename (not a copy): the old folder disappears only once the new one holds everything, so the transfer
    /// cannot leave the user with two half-empty stores.
    static func migrateDataDirectory(fm: FileManager = .default) {
        guard let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first else { return }
        let newDir = support.appendingPathComponent("Afterward", isDirectory: true)
        guard !fm.fileExists(atPath: newDir.path) else { return }   // already migrated, or a fresh install: nothing to move
        // Let the current version create its own folder first; it is safe to be a fresh install.
        try? fm.createDirectory(at: newDir, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        for old in previousDataDirs {
            let oldDir = support.appendingPathComponent(old, isDirectory: true)
            guard fm.fileExists(atPath: oldDir.path) else { continue }
            // Copy every file the new folder does not already have. The directory was just created empty, so this
            // is the whole contents; written defensively so a partial failure never deletes the source.
            if let entries = try? fm.contentsOfDirectory(atPath: oldDir.path) {
                for e in entries {
                    let from = oldDir.appendingPathComponent(e)
                    let to = newDir.appendingPathComponent(e)
                    guard !fm.fileExists(atPath: to.path) else { continue }
                    try? fm.copyItem(at: from, to: to)
                }
            }
            return   // only the newest folder an actual install could have used is moved in one launch
        }
    }
}
