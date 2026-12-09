import Foundation
import Testing
@testable import AfterwardKit

@Suite("First-run results marker", .serialized)
struct FirstRunMarkerTests {
    // Onboarding used to be one flag ("onboarded") set the moment the scan started, which made the background
    // flow able to lose the results screen for good: background the scan, quit, and the next launch considered
    // onboarding finished. Two markers now distinguish "picked tools" from "saw the results".

    private func fresh() -> UserDefaults {
        let d = UserDefaults(suiteName: "test.firstrun.\(UUID().uuidString)")!
        d.removePersistentDomain(forName: d.volatileDomainNames.first ?? "")
        return d
    }

    @Test func backfillMarksExistingOnboardedUsersAsSeen() {
        let d = fresh()
        d.set(true, forKey: "onboarded")
        d.removeObject(forKey: "firstRunResultsSeen")
        Migration.backfillResultsSeen(defaults: d)
        #expect(d.bool(forKey: "firstRunResultsSeen"))
    }

    @Test func backfillNeverMarksFreshInstallsAsSeen() {
        let d = fresh()
        d.set(false, forKey: "onboarded")
        d.removeObject(forKey: "firstRunResultsSeen")
        Migration.backfillResultsSeen(defaults: d)
        #expect(!d.bool(forKey: "firstRunResultsSeen"))
    }

    @Test func backfillLeavesAnExplicitFalseAlone() {
        // A user who backgrounded the first scan and quit has an explicit false. The backfill must not flip it
        // to true — their results are still owed.
        let d = fresh()
        d.set(true, forKey: "onboarded")
        d.set(false, forKey: "firstRunResultsSeen")
        Migration.backfillResultsSeen(defaults: d)
        #expect(!d.bool(forKey: "firstRunResultsSeen"))
    }

    @Test @MainActor func completeOnboardingMarksResultsSeen() {
        let d = fresh()
        d.set(true, forKey: "onboarded")
        d.set(false, forKey: "firstRunResultsSeen")
        UserDefaults.standard.set(false, forKey: "firstRunResultsSeen")
        defer { UserDefaults.standard.set(true, forKey: "firstRunResultsSeen") }
        let store = Store()
        store.needsOnboarding = true
        store.completeOnboarding()
        #expect(UserDefaults.standard.bool(forKey: "firstRunResultsSeen"))
        #expect(!store.needsOnboarding)
    }
}
