import Foundation
import Testing
@testable import AfterwardKit

/// Cleanup must not offer something it will then refuse. The three items this Mac reported as
/// "could not be removed" were all unreachable by the safety rule, so they must never be listed
/// as reclaimable and never reach a basket.
@MainActor @Suite struct ReclaimOffersOnlyRemovableTests {
    private func entry(_ name: String, _ path: String, _ kind: Kind = .workspace) -> Entry {
        var e = Entry(id: "x:" + path, kind: kind, name: name, path: path, repoPath: nil, repoName: "r", branch: nil, sources: [.dev])
        e.size = 1_000_000; e.measured = true
        Classifier.classify(&e, staleDays: 14)
        return e
    }

    /// The exact shapes from the report: a folder directly under home, and two scratch folders outside home.
    @Test func refusesThePathsThatFailedInTheReport() {
        let h = FakeHome()
        let cases: [(String, String)] = [
            ("Trash", h.path + "/.Trash"),
            ("tin-provider-proxy", "/var/folders/xy/T/opencode/tin-provider-proxy"),
            ("wt", "/tmp/claude-501/-Users-someone/scratchpad/wt"),
        ]
        for (name, path) in cases {
            #expect(Cleaner.refusal(path: path, home: h.path) != nil, "\(name) must be refused")
            #expect(!Cleaner.isSafeToRemove(path: path, home: h.path), "\(name) must not be removable")
        }
    }

    /// A refused path is never offered as reclaimable, whatever bucket it would otherwise land in.
    @Test func refusedPathsAreNeverOffered() {
        let h = FakeHome()
        let refusedWorkspace = entry("wt", "/tmp/claude-501/scratchpad/wt")
        let refusedCache = entry("Trash", h.path + "/.Trash", .cache)
        let offered = entry("project", h.dir("Developer/project"))

        let stats = Stats([refusedWorkspace, refusedCache, offered], keep: [])
        let items = ReclaimPlanner.items(stats, home: h.path)
        let offeredPaths = Set(items.flatMap { $0.entries.map(\.path) })

        #expect(!offeredPaths.contains(refusedWorkspace.path), "a refused workspace must not be offered")
        #expect(!offeredPaths.contains(refusedCache.path), "a refused cache must not be offered")

        // And the same holds once the basket turns those items into a plan.
        let plan = Basket().plan(items)
        let planned = Set((plan.purge + plan.removeSafe + plan.removeRisky).map(\.path))
        #expect(!planned.contains(refusedWorkspace.path))
        #expect(!planned.contains(refusedCache.path))
    }

    /// The reason is a sentence the user can act on, and it names the rule that stopped it.
    @Test func theReasonSaysWhatStoppedIt() {
        let h = FakeHome()
        let direct = Cleaner.refusal(path: h.path + "/.Trash", home: h.path)
        #expect(direct?.contains("directly under your home folder") == true, "got: \(direct ?? "nil")")
        let outside = Cleaner.refusal(path: "/tmp/somewhere/else", home: h.path)
        #expect(outside?.contains("outside your home folder") == true, "got: \(outside ?? "nil")")
        #expect(Cleaner.refusal(path: h.dir("Developer/project"), home: h.path) == nil)
    }
}
